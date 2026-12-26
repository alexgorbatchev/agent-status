use agent_common::types::*;
use agent_ingester::{
    classifier::Config,
    ingestion::{Ingestion, StateChange},
};
use agent_status_store::read;
use rusqlite::Connection;
fn frame(seq: i64, event: &str) -> TelemetryFrame {
    TelemetryFrame {
        version: "1.0".into(),
        seq,
        env_id: "env".into(),
        environment: EnvironmentInfo {
            id: "env".into(),
            label: "Local".into(),
            platform: "linux".into(),
            ..Default::default()
        },
        agent_id: "agent".into(),
        session_id: "session".into(),
        pid: 12,
        harness: HarnessType::Pi,
        event_type: event.into(),
        timestamp: 1000 + seq,
        ..Default::default()
    }
}
fn ingester() -> Ingestion {
    let mut db = Connection::open_in_memory().unwrap();
    agent_status_store::schema::migrate(&mut db).unwrap();
    Ingestion::from_connection(db, Config::default())
}
#[test]
fn telemetry_state_usage_and_delivery_cursor_commit_as_one_transaction() {
    let mut ingest = ingester();
    let mut first = frame(1, "tool_call");
    first.harness = HarnessType::ClaudeCode;
    first.data.tool_name = Some("Skill".into());
    first.data.tool_input =
        Some(serde_json::from_value(serde_json::json!({"skill":"review"})).unwrap());
    first.data.usage = Some(TokenUsage {
        input: 10,
        output: 2,
        ..Default::default()
    });
    ingest.connection().execute_batch("CREATE TRIGGER reject_events BEFORE INSERT ON telemetry_events BEGIN SELECT RAISE(ABORT,'controlled failure'); END;").unwrap();
    assert!(
        ingest
            .process_frames("env", &[first.clone()], 1001)
            .is_err()
    );
    assert_eq!(read::last_sequence(ingest.connection(), "env").unwrap(), 0);
    assert!(read::agent(ingest.connection(), "agent", 1001).is_err());
    ingest
        .connection()
        .execute_batch("DROP TRIGGER reject_events")
        .unwrap();
    let batch = ingest
        .process_frames("env", &[first.clone()], 1001)
        .unwrap();
    assert_eq!(batch.up_to, 1);
    assert_eq!(batch.updates.len(), 1);
    assert_eq!(batch.events.len(), 1);
    assert_eq!(batch.updates[0].activity.usage.input, 10);
    let replay = ingest.process_frames("env", &[first], 1002).unwrap();
    assert_eq!(replay.up_to, 1);
    assert!(replay.updates.is_empty());
    assert_eq!(
        read::events(ingest.connection(), "agent", 100, 0, None, 1002)
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        read::usage(ingest.connection(), "agent", 1002)
            .unwrap()
            .skills[0]
            .count,
        1
    );
}
#[test]
fn batches_validate_environment_binding_and_atomic_state_changes() {
    let mut ingest = ingester();
    ingest
        .process_frames("env", &[frame(1, "turn_start")], 1001)
        .unwrap();
    let mut bad = frame(3, "thinking");
    bad.env_id = "other".into();
    assert!(
        ingest
            .process_frames("env", &[frame(2, "tool_result"), bad], 1003)
            .is_err()
    );
    assert_eq!(read::last_sequence(ingest.connection(), "env").unwrap(), 1);
    let mut invalid = frame(2, "thinking");
    invalid.version = "2.0".into();
    assert!(ingest.process_frames("env", &[invalid], 1003).is_err());
    let hidden = ingest
        .change_state(
            "agent",
            StateChange {
                is_hidden: Some(true),
                ..Default::default()
            },
            2000,
        )
        .unwrap();
    assert!(hidden.is_hidden);
    assert_eq!(hidden.hidden_at, Some(2000));
    assert!(
        ingest
            .change_state(
                "missing",
                StateChange {
                    dismiss_completion: Some(true),
                    ..Default::default()
                },
                2000
            )
            .is_err()
    );
    let shown = ingest
        .change_state(
            "agent",
            StateChange {
                is_hidden: Some(false),
                dismiss_completion: Some(true),
            },
            2100,
        )
        .unwrap();
    assert!(!shown.is_hidden);
    assert!(shown.hidden_at.is_none());
}

#[test]
fn persistent_lifecycle_hello_heartbeat_timers_summaries_and_pruning() {
    use agent_ingester::summarizer::SummaryResult;
    use std::time::Duration;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.sqlite");
    let mut ingest = Ingestion::open(
        &path,
        Config {
            idle_grace: Duration::from_millis(10),
            summarize: true,
            ..Default::default()
        },
    )
    .unwrap();
    let env = EnvironmentInfo {
        id: "env".into(),
        platform: "linux".into(),
        label: "Local".into(),
        ..Default::default()
    };
    assert!(ingest.hello(EnvironmentInfo::default(), 0, 1000).is_err());
    assert_eq!(
        ingest
            .hello(env.clone(), 0, 1000)
            .unwrap()
            .last_heartbeat_at,
        1000
    );
    ingest
        .classifier_mut()
        .pricing_mut()
        .merge_json(br#"{"local":{"input_cost_per_token":0.5}}"#)
        .unwrap();
    let mut start = frame(1, "tool_call");
    start.data.tool_name = Some("read".into());
    start.data.model = Some("local".into());
    start.data.usage = Some(TokenUsage {
        input: 2,
        ..Default::default()
    });
    let batch = ingest.process_frames("env", &[start], 1001).unwrap();
    assert_eq!(batch.updates[0].activity.cost.as_ref().unwrap().total, 1.0);
    let job = &batch.summaries[0];
    let result = SummaryResult {
        action: "Investigating migration".into(),
        phase: Some(AgentPhase::Investigating),
        ..Default::default()
    };
    let updated = ingest
        .apply_summary("agent", job, result.clone(), 1002)
        .unwrap()
        .unwrap();
    assert_eq!(updated.activity.action, "Investigating migration");
    assert!(
        ingest
            .apply_summary("agent", job, result, 1003)
            .unwrap()
            .is_none()
    );
    assert!(
        ingest
            .apply_summary("missing", job, SummaryResult::default(), 1003)
            .unwrap()
            .is_none()
    );
    let mut end = frame(2, "turn_end");
    end.data.stop_reason = Some("stop".into());
    ingest.process_frames("env", &[end], 1002).unwrap();
    assert!(ingest.tick(1011).unwrap().updates.is_empty());
    let complete = ingest.tick(1012).unwrap();
    assert_eq!(
        complete.updates[0].activity.has_unseen_completion,
        Some(true)
    );
    ingest.connection().execute_batch("CREATE TRIGGER reject_visibility BEFORE UPDATE OF is_hidden ON agents BEGIN SELECT RAISE(ABORT,'controlled'); END;").unwrap();
    assert!(
        ingest
            .change_state(
                "agent",
                StateChange {
                    is_hidden: Some(true),
                    dismiss_completion: Some(true),
                },
                1013
            )
            .is_err()
    );
    assert_eq!(
        read::agent(ingest.connection(), "agent", 1013)
            .unwrap()
            .activity
            .has_unseen_completion,
        Some(true)
    );
    ingest
        .connection()
        .execute_batch("DROP TRIGGER reject_visibility")
        .unwrap();
    ingest
        .change_state(
            "agent",
            StateChange {
                dismiss_completion: Some(true),
                ..Default::default()
            },
            1014,
        )
        .unwrap();
    ingest.heartbeat("env", 1020, 3).unwrap();
    assert_eq!(
        read::environments(ingest.connection(), 1020).unwrap()[0].last_heartbeat_at,
        1020
    );
    assert_eq!(
        ingest
            .connection()
            .query_row(
                "SELECT dropped_frames FROM environments WHERE id='env'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        3
    );
    ingest.hello(env.clone(), 2, 1021).unwrap();
    assert_eq!(read::last_sequence(ingest.connection(), "env").unwrap(), 2);
    ingest.hello(env, 0, 1022).unwrap();
    assert_eq!(read::last_sequence(ingest.connection(), "env").unwrap(), 0);
    assert!(
        ingest
            .change_state("agent", StateChange::default(), 1022)
            .is_err()
    );
    drop(ingest);
    let mut reopened = Ingestion::open(&path, Config::default()).unwrap();
    assert!(
        read::agent(reopened.connection(), "agent", 1023)
            .unwrap()
            .activity
            .has_unseen_completion
            .is_none()
    );
    reopened.prune(31 * 24 * 3600 * 1000).unwrap();
    assert!(read::agent(reopened.connection(), "agent", 31 * 24 * 3600 * 1000).is_err());
}

#[test]
fn failed_background_batch_cannot_commit_updates_without_delivering_them() {
    use std::time::Duration;
    let mut ingest = Ingestion::from_connection(
        agent_status_store::open_writer(":memory:").unwrap(),
        Config {
            idle_grace: Duration::from_millis(10),
            ..Default::default()
        },
    );
    let first = frame(1, "turn_start");
    let mut second = frame(2, "turn_start");
    second.agent_id = "second".into();
    second.session_id = "second-session".into();
    ingest
        .process_frames("env", &[first, second], 1002)
        .unwrap();
    let mut end_first = frame(3, "turn_end");
    end_first.data.stop_reason = Some("stop".into());
    let mut end_second = frame(4, "turn_end");
    end_second.agent_id = "second".into();
    end_second.session_id = "second-session".into();
    end_second.data.stop_reason = Some("stop".into());
    ingest
        .process_frames("env", &[end_first, end_second], 1004)
        .unwrap();
    ingest.connection().execute_batch("CREATE TRIGGER reject_second BEFORE UPDATE ON agents WHEN NEW.id='second' BEGIN SELECT RAISE(ABORT,'controlled failure'); END;").unwrap();
    assert!(ingest.tick(1014).is_err());
    assert_eq!(
        read::agent(ingest.connection(), "agent", 1014)
            .unwrap()
            .activity
            .activity,
        ActivityState::Busy
    );
    ingest
        .connection()
        .execute_batch("DROP TRIGGER reject_second")
        .unwrap();
    let batch = ingest.tick(1014).unwrap();
    assert_eq!(batch.updates.len(), 2);
    assert!(
        batch
            .updates
            .iter()
            .all(|agent| agent.activity.has_unseen_completion == Some(true))
    );
}

fn sourced(seq: i64, event: &str, id: &str) -> TelemetryFrame {
    let mut frame = frame(seq, event);
    frame.timestamp = 1000;
    frame.data.content = Some("yes".into());
    frame.source = Some(EventSource {
        id: id.into(),
        revision: None,
        updated_at: None,
    });
    frame
}
fn stored(ingest: &Ingestion) -> Vec<TelemetryFrame> {
    read::events(ingest.connection(), "agent", 100, 0, None, 1000).unwrap()
}
fn priced(ingest: &mut Ingestion) {
    ingest
        .classifier_mut()
        .pricing_mut()
        .merge_json(br#"{"local":{"input_cost_per_token":0.5}}"#)
        .unwrap();
}

#[test]
fn resent_events_change_nothing_after_restart_sequence_reset_and_event_expiry() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.sqlite");
    let mut ingest = Ingestion::open(&path, Config::default()).unwrap();
    priced(&mut ingest);
    let session = |from: i64| {
        let mut call = sourced(from + 1, "tool_call", "2");
        call.data.tool_name = Some("mcp__github__list_issues".into());
        let mut end = sourced(from + 2, "turn_end", "3");
        end.data.model = Some("local".into());
        end.data.usage = Some(TokenUsage {
            input: 4,
            ..Default::default()
        });
        [sourced(from, "turn_start", "1"), call, end]
    };
    let first = ingest.process_frames("env", &session(1), 1003).unwrap();
    assert_eq!(first.updates.len(), 3);
    let agent = read::agent(ingest.connection(), "agent", 1000).unwrap();
    let events = stored(&ingest);
    assert_eq!(events.len(), 3);
    assert_eq!(agent.activity.usage.input, 4);
    assert_eq!(agent.activity.cost.as_ref().unwrap().total, 2.0);

    let resend = |ingest: &mut Ingestion, from| {
        let batch = ingest.process_frames("env", &session(from), 1003).unwrap();
        assert_eq!(batch.up_to, from + 2);
        assert!(batch.updates.is_empty() && batch.events.is_empty() && batch.summaries.is_empty());
        assert_eq!(
            read::last_sequence(ingest.connection(), "env").unwrap(),
            from + 2
        );
        assert_eq!(
            read::agent(ingest.connection(), "agent", 1000).unwrap(),
            agent
        );
        let usage = read::usage(ingest.connection(), "agent", 1000).unwrap();
        assert_eq!(usage.mcp[0].count, 1);
    };
    resend(&mut ingest, 4);
    assert_eq!(stored(&ingest), events);
    drop(ingest);

    let mut ingest = Ingestion::open(&path, Config::default()).unwrap();
    priced(&mut ingest);
    ingest.hello(agent.environment.clone(), 0, 1003).unwrap();
    resend(&mut ingest, 1);
    assert_eq!(stored(&ingest), events);

    ingest.prune(48 * 3600 * 1000 + 1001).unwrap();
    assert!(stored(&ingest).is_empty());
    let environment = read::environments(ingest.connection(), 1003)
        .unwrap()
        .remove(0);
    ingest.hello(environment, 0, 1003).unwrap();
    resend(&mut ingest, 1);
    assert!(stored(&ingest).is_empty());
}

#[test]
fn identical_messages_from_different_records_are_all_kept() {
    let mut ingest = ingester();
    let mut child = sourced(3, "turn_start", "1");
    child.subagent_id = Some("child".into());
    let mut unsourced = sourced(4, "turn_start", "");
    unsourced.source = None;
    let mut unsourced_again = unsourced.clone();
    unsourced_again.seq = 5;
    ingest
        .process_frames(
            "env",
            &[
                sourced(1, "turn_start", "1"),
                sourced(2, "turn_start", "2"),
                child,
                unsourced,
                unsourced_again,
                sourced(6, "turn_start", "2"),
            ],
            1006,
        )
        .unwrap();
    let events = stored(&ingest);
    assert_eq!(events.len(), 5);
    assert!(
        events
            .iter()
            .all(|event| event.data.content.as_deref() == Some("yes"))
    );
}

#[test]
fn an_edited_record_replaces_its_event_and_its_tokens_even_after_expiry() {
    let mut ingest = ingester();
    priced(&mut ingest);
    let edited = |seq, revision: &str, input| {
        let mut frame = sourced(seq, "turn_end", "message");
        frame.source.as_mut().unwrap().revision = Some(revision.into());
        frame.data.content = Some(revision.into());
        frame.data.model = Some("local".into());
        frame.data.usage = Some(TokenUsage {
            input,
            total: input + 1,
            ..Default::default()
        });
        frame
    };
    let mut other = edited(1, "other", 100);
    other.source.as_mut().unwrap().id = "other".into();
    let check = |ingest: &Ingestion, input: i64| {
        let activity = read::agent(ingest.connection(), "agent", 1000)
            .unwrap()
            .activity;
        assert_eq!(activity.usage.input, 100 + input);
        assert_eq!(activity.usage.total, 101 + input + 1);
        assert_eq!(activity.cost.unwrap().total, 50.0 + input as f64 / 2.0);
    };
    ingest
        .process_frames("env", &[other, edited(2, "draft", 2)], 1002)
        .unwrap();
    check(&ingest, 2);
    ingest
        .process_frames("env", &[edited(3, "final", 6)], 1003)
        .unwrap();
    check(&ingest, 6);
    let events = stored(&ingest);
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].data.content.as_deref(), Some("final"));
    assert!(
        ingest
            .process_frames("env", &[edited(4, "final", 6)], 1004)
            .unwrap()
            .updates
            .is_empty()
    );
    ingest.prune(48 * 3600 * 1000 + 1001).unwrap();
    ingest
        .process_frames("env", &[edited(5, "late", 8)], 1005)
        .unwrap();
    check(&ingest, 8);
    assert_eq!(stored(&ingest).len(), 1);
}

#[test]
fn a_failed_batch_forgets_its_sources_so_the_retry_is_stored() {
    let mut ingest = ingester();
    ingest.connection().execute_batch("CREATE TRIGGER reject_cursor BEFORE INSERT ON observer_cursors BEGIN SELECT RAISE(ABORT,'controlled failure'); END;").unwrap();
    let event = [sourced(1, "turn_start", "1")];
    assert!(ingest.process_frames("env", &event, 1001).is_err());
    ingest
        .connection()
        .execute_batch("DROP TRIGGER reject_cursor")
        .unwrap();
    let batch = ingest.process_frames("env", &event, 1001).unwrap();
    assert_eq!(batch.updates.len(), 1);
    assert_eq!(stored(&ingest).len(), 1);
}

#[test]
fn resending_every_revision_of_a_finished_turn_leaves_the_agent_finished() {
    let mut ingest = Ingestion::from_connection(
        agent_status_store::open_writer(":memory:").unwrap(),
        Config {
            idle_grace: std::time::Duration::from_millis(10),
            ..Default::default()
        },
    );
    let revised = |seq, event: &str, id: &str, revision: &str| {
        let mut frame = sourced(seq, event, id);
        frame.source.as_mut().unwrap().revision = Some(revision.into());
        frame.data.tool_name = Some("bash".into());
        frame.data.tool_call_id = Some("call".into());
        frame
    };
    let mut end = revised(4, "turn_end", "end", "a");
    end.data.stop_reason = Some("stop".into());
    let turn = [
        revised(1, "tool_call", "call", "a"),
        revised(2, "tool_call", "call", "b"),
        revised(3, "tool_result", "result", "a"),
        end,
    ];
    ingest.process_frames("env", &turn, 1000).unwrap();
    ingest.tick(1010).unwrap();
    let mut finished = read::agent(ingest.connection(), "agent", 1010).unwrap();
    assert_eq!(finished.activity.activity, ActivityState::Idle);
    assert_eq!(finished.activity.has_unseen_completion, Some(true));
    ingest.hello(finished.environment.clone(), 0, 1010).unwrap();
    finished.environment.last_heartbeat_at = 1010;
    let events = stored(&ingest);
    let batch = ingest.process_frames("env", &turn, 1010).unwrap();
    assert_eq!(batch.up_to, 4);
    assert!(batch.updates.is_empty() && batch.events.is_empty());
    assert_eq!(
        read::agent(ingest.connection(), "agent", 1010).unwrap(),
        finished
    );
    assert_eq!(stored(&ingest), events);
}

#[test]
fn an_edited_record_replaces_its_usage_even_after_its_event_expired() {
    let mut ingest = ingester();
    let prompt = |seq, command: &str| {
        let mut frame = sourced(seq, "turn_start", "prompt");
        frame.source.as_mut().unwrap().revision = Some(command.into());
        frame.harness = HarnessType::ClaudeCode;
        frame.data.content = Some(format!(
            "<command-name>/{command}</command-name>\n<command-message>{command}</command-message>"
        ));
        frame
    };
    let commands = |ingest: &Ingestion| {
        read::usage(ingest.connection(), "agent", 1000)
            .unwrap()
            .commands
            .into_iter()
            .map(|entry| (entry.name, entry.count))
            .collect::<Vec<_>>()
    };
    let mut other = prompt(1, "keep");
    other.source.as_mut().unwrap().id = "other".into();
    ingest
        .process_frames(
            "env",
            &[other, prompt(2, "first"), prompt(3, "second")],
            1003,
        )
        .unwrap();
    let mut found = commands(&ingest);
    found.sort();
    let name = |command: &str| found.iter().any(|(name, _)| name.contains(command));
    assert!(
        found.len() == 2 && name("keep") && name("second"),
        "{found:?}"
    );
    ingest.prune(48 * 3600 * 1000 + 1001).unwrap();
    ingest
        .process_frames("env", &[prompt(4, "third")], 1004)
        .unwrap();
    let mut found = commands(&ingest);
    found.sort();
    let name = |command: &str| found.iter().any(|(name, _)| name.contains(command));
    assert!(
        found.len() == 2 && name("keep") && name("third"),
        "{found:?}"
    );
}

#[test]
fn an_archive_keeps_history_until_observation_is_requested_explicitly() {
    use std::time::Duration;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.sqlite");
    let within_window = 1000 + 179 * 24 * 3600 * 1000;
    let past_window = 1000 + 181 * 24 * 3600 * 1000;
    let later = 1000 + read::LIVE_WINDOW_MS * 100;
    let open = |requested, expected| {
        let mut ingest = Ingestion::open(&path, Config::default()).unwrap();
        assert_eq!(ingest.configure_retention(requested).unwrap(), expected);
        ingest
    };
    let mut ingest = open(Some(Retention::Archival), Retention::Archival);
    ingest
        .process_frames(
            "env",
            &[frame(1, "turn_start"), frame(2, "run_exited")],
            1002,
        )
        .unwrap();
    // Within 180 days, archival mode keeps both raw events and sessions.
    ingest.prune(within_window).unwrap();
    assert_eq!(stored(&ingest).len(), 2);
    // With archival event retention disabled (0), raw events survive indefinitely.
    ingest.set_archival_event_retention(Duration::ZERO);
    ingest.prune(later).unwrap();
    assert_eq!(stored(&ingest).len(), 2);
    drop(ingest);

    // Losing the retention-mode setting in a redeploy must not delete the archive's sessions,
    // while default 180-day archival event expiry trims old raw events and keeps sessions/totals.
    let mut ingest = open(None, Retention::Archival);
    assert_eq!(
        ingest.archival_event_retention(),
        Duration::from_secs(180 * 24 * 3600)
    );
    ingest.prune(past_window).unwrap();
    assert!(stored(&ingest).is_empty());
    assert!(read::agent(ingest.connection(), "agent", past_window).is_ok());
    drop(ingest);

    let mut ingest = open(Some(Retention::Observation), Retention::Observation);
    ingest.prune(later).unwrap();
    assert!(stored(&ingest).is_empty());
    assert!(read::agent(ingest.connection(), "agent", later).is_err());
    drop(ingest);
    open(None, Retention::Observation);
}

#[test]
fn ingestion_strips_inline_images_truncates_oversized_fields_and_skips_expired_archival_events() {
    use std::time::Duration;
    let mut ingest = Ingestion::open(":memory:", Config::default()).unwrap();
    ingest
        .configure_retention(Some(Retention::Archival))
        .unwrap();
    ingest.set_archival_event_retention(Duration::from_secs(180 * 24 * 3600));
    let now = 2_000_000_000_000i64;
    let old = now - 200 * 24 * 3600 * 1000;

    // Recent frame with inline image and >256 KiB tool output is sanitized before storage and broadcast.
    let mut recent = frame(1, "tool_result");
    recent.timestamp = now - 1000;
    recent.source = Some(EventSource {
        id: "recent-1".into(),
        revision: Some("r1".into()),
        updated_at: Some(now - 1000),
    });
    recent.data.images = vec![Image {
        media_type: "image/png".into(),
        data: "q6ur".repeat(2048),
        ..Default::default()
    }];
    recent.data.tool_output = Some("X".repeat(300 * 1024));
    let batch = ingest.process_frames("env", &[recent], now).unwrap();
    assert!(batch.events[0].data.images[0].data.is_empty());
    assert!(batch.events[0].data.tool_output.as_ref().unwrap().len() <= 256 * 1024);

    let saved = read::events(ingest.connection(), "agent", 10, 0, None, now).unwrap();
    assert_eq!(saved.len(), 1);
    assert!(saved[0].data.images[0].data.is_empty());
    assert_eq!(saved[0].data.images[0].media_type, "image/png");
    assert_eq!(
        saved[0].data.native.as_ref().unwrap()["strippedImages"][0]["byteSize"],
        2048 * 3
    );
    assert!(saved[0].data.tool_output.as_ref().unwrap().len() <= 256 * 1024);

    // Historical frame older than 180d updates session totals/sources without writing raw telemetry_events.
    let mut ancient = frame(2, "turn_end");
    ancient.is_historical = true;
    ancient.timestamp = old;
    ancient.source = Some(EventSource {
        id: "ancient-1".into(),
        revision: Some("r1".into()),
        updated_at: Some(old),
    });
    ancient.data.usage = Some(TokenUsage {
        input: 77,
        output: 33,
        total: 110,
        ..Default::default()
    });
    ingest
        .process_frames("env", &[ancient.clone()], now)
        .unwrap();
    assert_eq!(
        read::agent(ingest.connection(), "agent", now)
            .unwrap()
            .activity
            .usage
            .total,
        110
    );
    // Only the recent event is in telemetry_events; the 200-day-old historical frame was not stored raw.
    assert_eq!(
        read::events(ingest.connection(), "agent", 10, 0, None, now)
            .unwrap()
            .len(),
        1
    );
    // Replaying the same ancient historical frame does not restore it either.
    ancient.seq = 3;
    ingest.process_frames("env", &[ancient], now).unwrap();
    assert_eq!(
        read::events(ingest.connection(), "agent", 10, 0, None, now)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn subagents_seen_before_a_restart_still_count() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.sqlite");
    let child = |seq, id: &str| {
        let mut frame = frame(seq, "thinking");
        frame.subagent_id = Some(id.into());
        frame
    };
    let mut ingest = Ingestion::open(&path, Config::default()).unwrap();
    ingest
        .process_frames(
            "env",
            &[child(1, "a"), child(2, "b"), frame(3, "run_exited")],
            1003,
        )
        .unwrap();
    drop(ingest);
    let mut ingest = Ingestion::open(&path, Config::default()).unwrap();
    let batch = ingest
        .process_frames("env", &[child(4, "a"), child(5, "c")], 1005)
        .unwrap();
    assert_eq!(batch.updates[1].activity.subagent_count, 3);
}

#[test]
fn a_late_event_with_an_old_time_does_not_age_an_active_agent() {
    let mut ingest = ingester();
    let mut restarted = frame(2, "run_started");
    restarted.timestamp = 5;
    let batch = ingest
        .process_frames("env", &[frame(1, "turn_start"), restarted], 1002)
        .unwrap();
    assert_eq!(batch.updates[1].activity.updated_at, 1001);
}

#[test]
fn sessions_from_every_harness_and_unknown_ones_are_stored_and_read_back() {
    let mut ingest = ingester();
    let names = [
        "claude-code",
        "pi",
        "codex",
        "opencode",
        "agy",
        "copilot",
        "cursor",
        "dsh",
        "gemini",
        "grok",
        "grokbot",
        "muse",
        "t3-code",
        "future-harness",
    ];
    let frames: Vec<_> = names
        .iter()
        .enumerate()
        .map(|(index, name)| {
            let mut frame = frame(index as i64 + 1, "turn_start");
            frame.harness = serde_json::from_value(serde_json::json!(name)).unwrap();
            frame.agent_id = format!("env:{name}:session");
            frame.data.content = Some(format!("prompt for {name}"));
            frame
        })
        .collect();
    assert_eq!(
        ingest.process_frames("env", &frames, 1100).unwrap().up_to,
        names.len() as i64
    );
    for name in names {
        let id = format!("env:{name}:session");
        let agent = read::agent(ingest.connection(), &id, 1100).unwrap();
        assert_eq!(agent.harness.as_str(), name);
        let events = read::events(ingest.connection(), &id, 10, 0, None, 1100).unwrap();
        assert_eq!(
            events[0].data.content.as_deref(),
            Some(format!("prompt for {name}").as_str())
        );
    }
}

fn finished_turn(harness: HarnessType) -> (Ingestion, AgentState) {
    let mut ingest = Ingestion::from_connection(
        agent_status_store::open_writer(":memory:").unwrap(),
        Config {
            idle_grace: std::time::Duration::from_millis(10),
            ..Default::default()
        },
    );
    let mut start = sourced(1, "turn_start", "prompt");
    let mut end = sourced(2, "turn_end", "end");
    end.data.stop_reason = Some("stop".into());
    end.timestamp = 2000;
    for frame in [&mut start, &mut end] {
        frame.harness = harness.clone();
        frame.source.as_mut().unwrap().revision = Some("first".into());
    }
    ingest.process_frames("env", &[start, end], 2000).unwrap();
    ingest.tick(2010).unwrap();
    let agent = read::agent(ingest.connection(), "agent", 2010).unwrap();
    assert_eq!(agent.activity.has_unseen_completion, Some(true));
    (ingest, agent)
}

#[test]
fn a_shell_command_the_user_runs_in_pi_leaves_the_turn_finished() {
    let (mut ingest, _) = finished_turn(HarnessType::Pi);
    let shell = |seq, event: &str| {
        let mut frame = sourced(seq, event, event);
        frame.timestamp = 3000;
        frame.data.role = Some("user".into());
        frame.data.tool_name = Some("bash".into());
        frame
    };
    let batch = ingest
        .process_frames(
            "env",
            &[shell(3, "tool_call"), shell(4, "tool_result")],
            3000,
        )
        .unwrap();
    let activity = &batch.updates[1].activity;
    assert_eq!(activity.activity, ActivityState::Idle);
    assert_eq!(activity.has_unseen_completion, Some(true));
    assert_eq!((&activity.active_tool, activity.updated_at), (&None, 3000));
    assert_eq!(stored(&ingest).len(), 4);

    // Claude Code records ordinary tool results as user messages.
    let (mut ingest, _) = finished_turn(HarnessType::ClaudeCode);
    let mut result = shell(3, "tool_result");
    result.harness = HarnessType::ClaudeCode;
    let batch = ingest.process_frames("env", &[result], 3000).unwrap();
    assert_eq!(batch.updates[0].activity.activity, ActivityState::Busy);
}

fn opencode_prompt(seq: i64, id: &str, timestamp: i64) -> TelemetryFrame {
    let mut frame = sourced(seq, "turn_start", id);
    frame.harness = HarnessType::Opencode;
    frame.timestamp = timestamp;
    frame.source.as_mut().unwrap().revision = Some("second".into());
    frame.data.last_prompt = Some("resent".into());
    frame
}

#[test]
fn a_resent_prompt_does_not_restart_its_finished_turn() {
    let (mut ingest, finished) = finished_turn(HarnessType::Opencode);
    let batch = ingest
        .process_frames("env", &[opencode_prompt(3, "prompt", 1000)], 3000)
        .unwrap();
    assert_eq!(batch.updates[0].activity, finished.activity);

    // Events stored before source identities existed are recognized by creation time.
    let (mut ingest, finished) = finished_turn(HarnessType::Opencode);
    ingest
        .connection()
        .execute("DELETE FROM event_sources", [])
        .unwrap();
    let batch = ingest
        .process_frames("env", &[opencode_prompt(3, "prompt", 1000)], 3000)
        .unwrap();
    assert_eq!(batch.updates[0].activity, finished.activity);
}

#[test]
fn a_new_prompt_starts_a_turn_even_when_a_timer_updated_the_agent_after_it_was_written() {
    let (mut ingest, finished) = finished_turn(HarnessType::Opencode);
    assert_eq!(finished.activity.updated_at, 2010);
    let batch = ingest
        .process_frames("env", &[opencode_prompt(3, "next", 2005)], 2012)
        .unwrap();
    assert_eq!(batch.updates[0].activity.activity, ActivityState::Busy);
    assert_eq!(batch.updates[0].activity.has_unseen_completion, None);
}

#[test]
fn quiet_events_inside_the_grace_period_do_not_keep_a_finished_turn_busy() {
    let mut shell = sourced(3, "tool_call", "shell");
    shell.data.role = Some("user".into());
    shell.data.tool_name = Some("bash".into());
    for (harness, quiet) in [
        (HarnessType::Pi, shell),
        (HarnessType::Opencode, opencode_prompt(3, "prompt", 1000)),
    ] {
        let mut ingest = Ingestion::from_connection(
            agent_status_store::open_writer(":memory:").unwrap(),
            Config {
                idle_grace: std::time::Duration::from_millis(10),
                ..Default::default()
            },
        );
        let mut start = sourced(1, "turn_start", "prompt");
        start.source.as_mut().unwrap().revision = Some("first".into());
        let mut end = sourced(2, "turn_end", "end");
        end.data.stop_reason = Some("stop".into());
        end.timestamp = 2000;
        start.harness = harness.clone();
        end.harness = harness.clone();
        ingest.process_frames("env", &[start, end], 2000).unwrap();
        ingest.process_frames("env", &[quiet], 2005).unwrap();
        let settled = ingest.tick(2010).unwrap();
        let activity = &settled.updates[0].activity;
        assert_eq!(activity.activity, ActivityState::Idle, "{harness:?}");
        assert_eq!(activity.has_unseen_completion, Some(true), "{harness:?}");
    }
}

#[test]
fn a_shell_command_does_not_disable_the_silence_timeout_of_a_dead_turn() {
    let mut ingest = Ingestion::from_connection(
        agent_status_store::open_writer(":memory:").unwrap(),
        Config {
            silence_timeout: std::time::Duration::from_millis(100),
            ..Default::default()
        },
    );
    let mut shell = sourced(2, "tool_result", "shell");
    shell.data.role = Some("user".into());
    ingest
        .process_frames("env", &[sourced(1, "turn_start", "prompt"), shell], 1000)
        .unwrap();
    let settled = ingest.tick(1200).unwrap();
    assert_eq!(settled.updates[0].activity.activity, ActivityState::Idle);
}

const SHARED: &str = "0199c0de-1111-7222-8333-444455556666";

/// A Codex event of a session that exists on several machines.
fn copy(environment: &str, seq: i64, event: &str, id: &str, timestamp: i64) -> TelemetryFrame {
    let mut frame = sourced(seq, event, id);
    frame.env_id = environment.into();
    frame.environment.id = environment.into();
    frame.environment.label = environment.into();
    frame.harness = HarnessType::Codex;
    frame.session_id = SHARED.into();
    frame.agent_id = format!("{environment}:codex:{SHARED}");
    frame.pid = if environment == "laptop" { 12 } else { 34 };
    frame.workspace.cwd = format!("/{environment}");
    frame.timestamp = timestamp;
    if matches!(event, "run_started" | "run_exited") {
        frame.source = None;
    }
    if event == "turn_end" {
        frame.data.stop_reason = Some("stop".into());
        frame.data.usage = Some(TokenUsage {
            input: 10,
            ..Default::default()
        });
    }
    frame
}
fn turn(environment: &str, seq: i64) -> Vec<TelemetryFrame> {
    vec![
        copy(environment, seq, "turn_start", "1", 1000),
        copy(environment, seq + 1, "turn_end", "2", 1100),
    ]
}
fn shared(ingest: &Ingestion) -> AgentState {
    let agents = read::agents(ingest.connection(), &Default::default(), 1000).unwrap();
    assert_eq!(agents.len(), 1, "{agents:?}");
    agents.into_iter().next().unwrap()
}
fn history(ingest: &Ingestion) -> Vec<TelemetryFrame> {
    read::events(ingest.connection(), &shared(ingest).id, 100, 0, None, 1000).unwrap()
}

#[test]
fn a_session_copied_to_another_machine_has_one_history_and_two_sources() {
    let mut ingest = ingester();
    ingest
        .process_frames("laptop", &turn("laptop", 1), 1100)
        .unwrap();
    let batch = ingest
        .process_frames("server", &turn("server", 1), 1100)
        .unwrap();
    assert_eq!(batch.up_to, 2);
    assert!(batch.updates.is_empty());
    let agent = shared(&ingest);
    assert_eq!(agent.environment.id, "laptop");
    assert_eq!(agent.source_environments, ["laptop", "server"]);
    assert_eq!(agent.activity.usage.input, 10);
    assert_eq!(history(&ingest).len(), 2);
    for environment in ["laptop", "server"] {
        let filter = read::AgentFilter {
            environment: Some(environment.into()),
            ..Default::default()
        };
        assert_eq!(
            read::agents(ingest.connection(), &filter, 1000)
                .unwrap()
                .len(),
            1
        );
    }
}

#[test]
fn a_copy_that_continues_elsewhere_moves_the_live_session_and_adds_only_new_events() {
    let mut ingest = ingester();
    ingest
        .process_frames("laptop", &turn("laptop", 1), 1100)
        .unwrap();
    ingest
        .process_frames("laptop", &[copy("laptop", 3, "run_exited", "", 1200)], 1200)
        .unwrap();
    let mut frames = vec![copy("server", 1, "run_started", "", 1300)];
    frames.extend(turn("server", 2));
    frames.push(copy("server", 4, "turn_start", "3", 1400));
    ingest.process_frames("server", &frames, 1400).unwrap();
    let agent = shared(&ingest);
    assert_eq!(agent.environment.id, "server");
    assert_eq!(agent.workspace.cwd, "/server");
    assert_eq!(agent.activity.lifecycle, LifecycleState::Running);
    assert_eq!(agent.activity.activity, ActivityState::Busy);
    assert_eq!(agent.activity.current_run.as_ref().unwrap().pid, 34);
    assert_eq!(agent.activity.usage.input, 10);
    let sourced = |ingest: &Ingestion| {
        history(ingest)
            .iter()
            .filter(|event| event.data.content.is_some() && !event.event_type.starts_with("run_"))
            .count()
    };
    assert_eq!(sourced(&ingest), 3);

    // The first machine no longer runs it, so its process ending changes nothing.
    ingest
        .process_frames("laptop", &[copy("laptop", 4, "run_exited", "", 1500)], 1500)
        .unwrap();
    assert_eq!(shared(&ingest).activity.lifecycle, LifecycleState::Running);
    // It takes the session back by opening and continuing it.
    ingest
        .process_frames(
            "laptop",
            &[
                copy("laptop", 5, "run_started", "", 1550),
                copy("laptop", 6, "turn_start", "4", 1600),
            ],
            1600,
        )
        .unwrap();
    let agent = shared(&ingest);
    assert_eq!(agent.environment.id, "laptop");
    assert_eq!(agent.activity.current_run.as_ref().unwrap().pid, 12);
    let open: i64 = ingest
        .connection()
        .query_row(
            "SELECT COUNT(*) FROM runs WHERE ended_at IS NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(open, 1);
}

#[test]
fn an_older_event_from_a_copy_joins_the_history_without_changing_live_state() {
    let mut ingest = ingester();
    let mut start = copy("laptop", 1, "turn_start", "5", 5000);
    start.data.title = Some("Current".into());
    ingest.process_frames("laptop", &[start], 5000).unwrap();
    let before = shared(&ingest);
    let mut old = copy("server", 1, "turn_end", "2", 1100);
    old.subagent_id = Some("child".into());
    old.data.title = Some("Old".into());
    ingest.process_frames("server", &[old], 5000).unwrap();
    let after = shared(&ingest);
    assert_eq!(after.environment.id, "laptop");
    assert_eq!(after.activity.usage.input, 10);
    assert_eq!(after.activity.subagent_count, 1);
    assert_eq!(after.activity.title, "Current");
    assert_eq!(after.activity.activity, before.activity.activity);
    assert_eq!(after.activity.updated_at, before.activity.updated_at);
    assert_eq!(after.activity.current_run, before.activity.current_run);
    assert_eq!(history(&ingest).len(), 2);
    // A timer saves in-memory state and must keep the added tokens.
    let settled = ingest.tick(5000 + 1800 * 1000).unwrap();
    assert_eq!(settled.updates[0].activity.usage.input, 10);
    assert_eq!(settled.updates[0].activity.subagent_count, 1);
}

#[test]
fn a_running_session_ignores_a_copy_opened_elsewhere_until_the_copy_continues() {
    let mut ingest = ingester();
    ingest
        .process_frames("laptop", &turn("laptop", 1), 1100)
        .unwrap();
    ingest
        .process_frames(
            "server",
            &[copy("server", 1, "run_started", "", 1200)],
            1200,
        )
        .unwrap();
    assert_eq!(shared(&ingest).environment.id, "laptop");
    // A machine that went away cannot report the end of its run.
    let later = 1100 + 60_000;
    ingest
        .process_frames(
            "server",
            &[copy("server", 2, "run_started", "", later)],
            later,
        )
        .unwrap();
    assert_eq!(shared(&ingest).environment.id, "server");
}

#[test]
fn an_older_copy_of_an_edited_record_does_not_replace_the_newer_one() {
    let mut ingest = ingester();
    let edited = |environment: &str, seq, revision: &str, updated_at| {
        let mut frame = copy(environment, seq, "agent_message", "part", 1000);
        let source = frame.source.as_mut().unwrap();
        source.revision = Some(revision.into());
        source.updated_at = Some(updated_at);
        frame.data.content = Some(revision.into());
        frame
    };
    ingest
        .process_frames("laptop", &[edited("laptop", 1, "final", 900)], 1000)
        .unwrap();
    ingest
        .process_frames("server", &[edited("server", 1, "draft", 800)], 1000)
        .unwrap();
    assert_eq!(history(&ingest)[0].data.content.as_deref(), Some("final"));
    ingest
        .process_frames("server", &[edited("server", 2, "newest", 950)], 1000)
        .unwrap();
    let events = history(&ingest);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].data.content.as_deref(), Some("newest"));
}

#[test]
fn sessions_whose_ids_are_not_globally_unique_stay_separate() {
    let mut ingest = ingester();
    for environment in ["laptop", "server"] {
        let mut frame = copy(environment, 1, "turn_start", "1", 1000);
        frame.session_id = "42".into();
        frame.agent_id = format!("{environment}:codex:42");
        ingest.process_frames(environment, &[frame], 1000).unwrap();
    }
    let agents = read::agents(ingest.connection(), &Default::default(), 1000).unwrap();
    assert_eq!(agents.len(), 2);
    // Naming another environment's agent directly is still refused.
    let mut foreign = copy("server", 2, "turn_start", "2", 1000);
    foreign.session_id = "42".into();
    foreign.agent_id = "laptop:codex:42".into();
    assert!(ingest.process_frames("server", &[foreign], 1000).is_err());
}

#[test]
fn a_failed_batch_from_a_copy_restores_the_shared_live_state() {
    let mut ingest = ingester();
    ingest
        .process_frames("laptop", &turn("laptop", 1), 1100)
        .unwrap();
    let before = shared(&ingest);
    ingest.connection().execute_batch("CREATE TRIGGER reject BEFORE INSERT ON observer_cursors WHEN NEW.environment_id='server' BEGIN SELECT RAISE(ABORT,'controlled failure'); END;").unwrap();
    let next = [copy("server", 1, "turn_start", "3", 1400)];
    assert!(ingest.process_frames("server", &next, 1400).is_err());
    assert_eq!(shared(&ingest), before);
    // The turn that ended before the failure still finishes on time.
    let settled = ingest.tick(1000 + 20_000).unwrap();
    assert_eq!(
        settled.updates[0].activity.has_unseen_completion,
        Some(true)
    );
}

#[test]
fn a_handover_drops_the_previous_machines_subagents_and_tools() {
    for restart in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.sqlite");
        let mut ingest = Ingestion::open(&path, Config::default()).unwrap();
        let mut child = copy("laptop", 2, "tool_call", "2", 1100);
        child.subagent_id = Some("child".into());
        child.data.tool_name = Some("Bash".into());
        let mut call = copy("laptop", 3, "tool_call", "3", 1200);
        call.data.tool_name = Some("Read".into());
        ingest
            .process_frames(
                "laptop",
                &[copy("laptop", 1, "turn_start", "1", 1000), child, call],
                1200,
            )
            .unwrap();
        if restart {
            drop(ingest);
            ingest = Ingestion::open(&path, Config::default()).unwrap();
        }
        let later = 100_000;
        ingest
            .process_frames(
                "server",
                &[copy("server", 1, "run_started", "", later)],
                later,
            )
            .unwrap();
        let opened = shared(&ingest).activity;
        assert_eq!(opened.activity, ActivityState::Idle, "restart: {restart}");
        assert_eq!(
            (opened.active_tool, opened.active_subagents.len()),
            (None, 0)
        );
        ingest
            .process_frames(
                "server",
                &[
                    copy("server", 2, "turn_start", "4", later + 1),
                    copy("server", 3, "turn_end", "5", later + 2),
                ],
                later + 2,
            )
            .unwrap();
        ingest.tick(later + 60_000).unwrap();
        let finished = shared(&ingest).activity;
        assert_eq!(finished.activity, ActivityState::Idle, "restart: {restart}");
        assert_eq!(finished.has_unseen_completion, Some(true));
        assert_eq!(finished.subagent_count, 1);
    }
}

#[test]
fn a_session_stays_open_while_any_machine_still_has_it_open() {
    let mut ingest = ingester();
    ingest
        .process_frames(
            "laptop",
            &[copy("laptop", 1, "run_started", "", 1000)],
            1000,
        )
        .unwrap();
    ingest
        .process_frames(
            "server",
            &[copy("server", 1, "run_started", "", 1100)],
            1100,
        )
        .unwrap();
    assert_eq!(shared(&ingest).environment.id, "laptop");
    let batch = ingest
        .process_frames("laptop", &[copy("laptop", 2, "run_exited", "", 1200)], 1200)
        .unwrap();
    assert_eq!(batch.up_to, 2);
    assert_eq!(batch.updates.len(), 2);
    let agent = shared(&ingest);
    assert_eq!(
        (agent.environment.id.as_str(), agent.workspace.cwd.as_str()),
        ("server", "/server")
    );
    assert_eq!(agent.activity.lifecycle, LifecycleState::Running);
    assert_eq!(agent.activity.current_run.unwrap().pid, 34);

    // The laptop opens it again and continues, then closes it. The server still has it open.
    ingest
        .process_frames(
            "laptop",
            &[
                copy("laptop", 3, "run_started", "", 1300),
                copy("laptop", 4, "turn_start", "1", 1400),
            ],
            1400,
        )
        .unwrap();
    assert_eq!(shared(&ingest).environment.id, "laptop");
    ingest
        .process_frames("laptop", &[copy("laptop", 5, "run_exited", "", 1500)], 1500)
        .unwrap();
    assert_eq!(shared(&ingest).environment.id, "server");
    ingest
        .process_frames("server", &[copy("server", 2, "run_exited", "", 1600)], 1600)
        .unwrap();
    assert_eq!(shared(&ingest).activity.lifecycle, LifecycleState::Exited);

    // A machine that stopped reporting cannot be trusted to still have it open.
    let mut ingest = ingester();
    ingest
        .process_frames(
            "laptop",
            &[copy("laptop", 1, "run_started", "", 1000)],
            1000,
        )
        .unwrap();
    ingest
        .process_frames(
            "server",
            &[copy("server", 1, "run_started", "", 1100)],
            1100,
        )
        .unwrap();
    ingest.heartbeat("laptop", 90_000, 0).unwrap();
    ingest
        .process_frames(
            "laptop",
            &[copy("laptop", 2, "run_exited", "", 90_000)],
            90_000,
        )
        .unwrap();
    assert_eq!(shared(&ingest).activity.lifecycle, LifecycleState::Exited);
}

#[test]
fn another_copy_of_a_known_record_never_takes_over_and_needs_proof_that_it_is_newer() {
    let edited = |environment: &str, seq, revision: &str, updated_at| {
        let mut frame = copy(environment, seq, "agent_message", "part", 1000);
        let source = frame.source.as_mut().unwrap();
        source.revision = Some(revision.into());
        source.updated_at = updated_at;
        frame.data.content = Some(revision.into());
        frame
    };
    for (first, second, expected) in [
        (Some(900), Some(900), "first"),
        (None, Some(800), "first"),
        (Some(900), None, "first"),
        (Some(900), Some(950), "second"),
    ] {
        let mut ingest = ingester();
        ingest
            .process_frames("laptop", &[edited("laptop", 1, "first", first)], 1000)
            .unwrap();
        ingest
            .process_frames("server", &[edited("server", 1, "second", second)], 1000)
            .unwrap();
        assert_eq!(
            history(&ingest)[0].data.content.as_deref(),
            Some(expected),
            "{first:?} {second:?}"
        );
        assert_eq!(shared(&ingest).environment.id, "laptop");
    }
}

#[test]
fn an_update_from_a_new_copy_lists_its_environment() {
    let mut ingest = ingester();
    ingest
        .process_frames("laptop", &turn("laptop", 1), 1100)
        .unwrap();
    let batch = ingest
        .process_frames(
            "server",
            &[copy("server", 1, "turn_start", "3", 1200)],
            1200,
        )
        .unwrap();
    assert_eq!(batch.updates[0].source_environments, ["laptop", "server"]);
}

#[test]
fn subagents_do_not_replace_the_process_that_has_a_copy_open() {
    let with_subagent = |mut frame: TelemetryFrame, id: &str| {
        frame.subagent_id = Some(id.into());
        frame
    };
    // A subagent inside a session, and a child session whose every event names itself.
    for own in [None, Some(SHARED)] {
        let main = |environment: &str, seq, event: &str, id: &str, at| {
            let frame = copy(environment, seq, event, id, at);
            match own {
                Some(id) => with_subagent(frame, id),
                None => frame,
            }
        };
        let inner = |environment: &str, seq, event: &str, at| {
            with_subagent(copy(environment, seq, event, "", at), "inner")
        };
        let mut ingest = ingester();
        ingest
            .process_frames(
                "laptop",
                &[
                    main("laptop", 1, "run_started", "", 1000),
                    inner("laptop", 2, "run_started", 1001),
                ],
                1001,
            )
            .unwrap();
        ingest
            .process_frames(
                "server",
                &[
                    main("server", 1, "run_started", "", 1100),
                    inner("server", 2, "run_started", 1101),
                    inner("server", 3, "run_exited", 1102),
                ],
                1102,
            )
            .unwrap();
        ingest
            .process_frames("laptop", &[inner("laptop", 3, "run_exited", 1200)], 1200)
            .unwrap();
        assert_eq!(shared(&ingest).environment.id, "laptop", "{own:?}");
        ingest
            .process_frames("laptop", &[main("laptop", 4, "run_exited", "", 1300)], 1300)
            .unwrap();
        let agent = shared(&ingest);
        assert_eq!(agent.environment.id, "server", "{own:?}");
        assert_eq!(agent.activity.lifecycle, LifecycleState::Running, "{own:?}");
        assert_eq!(agent.activity.current_run.unwrap().pid, 34, "{own:?}");
    }
}

#[test]
fn a_machine_that_was_briefly_offline_can_take_its_open_session_back() {
    let mut ingest = ingester();
    ingest
        .process_frames(
            "laptop",
            &[copy("laptop", 1, "run_started", "", 1000)],
            1000,
        )
        .unwrap();
    let later = 100_000;
    ingest
        .process_frames(
            "server",
            &[
                copy("server", 1, "run_started", "", later),
                copy("server", 2, "turn_start", "1", later),
            ],
            later,
        )
        .unwrap();
    assert_eq!(shared(&ingest).environment.id, "server");
    ingest.heartbeat("laptop", later + 1000, 0).unwrap();
    ingest
        .process_frames(
            "server",
            &[copy("server", 3, "run_exited", "", later + 2000)],
            later + 2000,
        )
        .unwrap();
    let agent = shared(&ingest);
    assert_eq!(agent.environment.id, "laptop");
    assert_eq!(agent.activity.lifecycle, LifecycleState::Running);
}

/// The session's own events name it as their subagent, as Codex, OpenCode and Antigravity child
/// sessions do.
fn as_child(mut frame: TelemetryFrame) -> TelemetryFrame {
    frame.subagent_id.get_or_insert_with(|| SHARED.into());
    frame
}

#[test]
fn a_child_session_behaves_like_any_other_session_across_machines_and_restarts() {
    const MACHINES: [&str; 3] = ["laptop", "server", "desktop"];
    let mut random = 7_u64;
    let mut next = |limit: usize| {
        random = random
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (random >> 33) as usize % limit
    };
    for round in 0..200 {
        let mut open = [false; 3];
        let mut sequence = [0_i64; 3];
        let mut steps = Vec::new();
        for step in 0..12 {
            let machine = next(3);
            let kinds: &[&str] = if open[machine] {
                &["turn_start", "turn_end", "tool_call", "run_exited", "inner"]
            } else {
                &["run_started"]
            };
            let kind = kinds[next(kinds.len())];
            open[machine] = kind != "run_exited";
            sequence[machine] += 1;
            let time = 10_000 * (step + 1);
            let event = if kind == "inner" { "tool_call" } else { kind };
            let mut frame = copy(
                MACHINES[machine],
                sequence[machine],
                event,
                &step.to_string(),
                time,
            );
            frame.data.title = None;
            if kind == "inner" {
                frame.subagent_id = Some("inner".into());
            }
            steps.push((machine, frame, next(4) == 0));
        }
        let run = |child: bool| {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("state.sqlite");
            let mut ingest = Ingestion::open(&path, Config::default()).unwrap();
            let mut states = Vec::new();
            for (machine, frame, restart) in &steps {
                let frame = if child {
                    as_child(frame.clone())
                } else {
                    frame.clone()
                };
                let time = frame.timestamp;
                for name in MACHINES {
                    let _ = ingest.heartbeat(name, time, 0);
                }
                ingest
                    .process_frames(MACHINES[*machine], &[frame], time)
                    .unwrap();
                ingest.tick(time + 6_000).unwrap();
                if *restart {
                    ingest = Ingestion::open(&path, Config::default()).unwrap();
                }
                let agent = shared(&ingest);
                states.push((agent.environment.id, agent.activity));
            }
            states
        };
        let (ordinary, child) = (run(false), run(true));
        assert_eq!(ordinary, child, "round {round}: {steps:?}");
        let (owner, activity) = ordinary.last().unwrap();
        let is_open = open.contains(&true);
        assert_eq!(
            activity.lifecycle == LifecycleState::Running,
            is_open,
            "round {round}"
        );
        if is_open {
            let machine = MACHINES.iter().position(|name| name == owner).unwrap();
            assert!(open[machine], "round {round}: {owner} closed the session");
        }
    }
}

#[test]
fn a_takeover_leaves_nothing_of_the_previous_machine_or_a_finished_turn() {
    for child in [false, true] {
        let own = |frame| if child { as_child(frame) } else { frame };
        let inner = |environment: &str, seq, event: &str, id: &str, at| {
            let mut frame = copy(environment, seq, event, id, at);
            frame.subagent_id = Some("inner".into());
            frame.data.tool_name = Some("Bash".into());
            frame
        };
        let send = |ingest: &mut Ingestion, frame: TelemetryFrame| {
            let (environment, time) = (frame.env_id.clone(), frame.timestamp);
            ingest.process_frames(&environment, &[frame], time).unwrap();
        };
        // A failed subagent on the first machine, then the machine closes.
        let mut ingest = ingester();
        send(&mut ingest, own(copy("laptop", 1, "run_started", "", 1000)));
        send(&mut ingest, own(copy("server", 1, "run_started", "", 1010)));
        send(&mut ingest, inner("laptop", 2, "error", "1", 1100));
        assert!(shared(&ingest).activity.last_error.is_some());
        send(&mut ingest, own(copy("laptop", 3, "run_exited", "", 1200)));
        let activity = shared(&ingest).activity;
        assert_eq!(activity.activity, ActivityState::Idle, "child: {child}");
        assert_eq!(activity.last_error, None, "child: {child}");
        assert!(!activity.action.contains("inner"), "{}", activity.action);

        // A record of the closed machine arrives late.
        send(&mut ingest, own(copy("laptop", 4, "turn_end", "2", 1300)));
        assert_eq!(shared(&ingest).environment.id, "server", "child: {child}");
        assert_eq!(shared(&ingest).activity.usage.input, 10);

        // A subagent's turn end takes over without marking the session busy.
        let mut ingest = ingester();
        send(&mut ingest, own(copy("laptop", 1, "run_started", "", 1000)));
        send(&mut ingest, own(copy("server", 1, "run_started", "", 1010)));
        send(&mut ingest, inner("server", 2, "turn_end", "1", 1100));
        let agent = shared(&ingest);
        assert_eq!(agent.environment.id, "server");
        assert_eq!(
            agent.activity.activity,
            ActivityState::Idle,
            "child: {child}"
        );
    }
}

#[test]
fn a_machine_whose_start_was_never_seen_can_still_continue_a_session() {
    let mut ingest = ingester();
    ingest
        .process_frames("laptop", &turn("laptop", 1), 1100)
        .unwrap();
    ingest
        .process_frames("laptop", &[copy("laptop", 3, "run_exited", "", 1200)], 1200)
        .unwrap();
    ingest
        .process_frames(
            "server",
            &[copy("server", 1, "turn_start", "3", 1300)],
            1300,
        )
        .unwrap();
    let agent = shared(&ingest);
    assert_eq!(agent.environment.id, "server");
    assert_eq!(agent.activity.lifecycle, LifecycleState::Running);
    // The laptop is known to have closed it, so a late record is only history.
    ingest
        .process_frames(
            "laptop",
            &[copy("laptop", 4, "agent_message", "9", 1400)],
            1400,
        )
        .unwrap();
    assert_eq!(shared(&ingest).environment.id, "server");
    // Opening it again lifts that.
    ingest
        .process_frames(
            "laptop",
            &[
                copy("laptop", 5, "run_started", "", 1500),
                copy("laptop", 6, "turn_start", "10", 1600),
            ],
            1600,
        )
        .unwrap();
    assert_eq!(shared(&ingest).environment.id, "laptop");
}

#[test]
fn child_sessions_request_no_ai_summaries() {
    for (child, expected) in [(false, true), (true, false)] {
        let mut ingest = Ingestion::from_connection(
            agent_status_store::open_writer(":memory:").unwrap(),
            Config {
                summarize: true,
                ..Default::default()
            },
        );
        let mut call = copy("laptop", 2, "tool_call", "2", 1010);
        call.data.tool_name = Some("Bash".into());
        let frames = [
            copy("laptop", 1, "turn_start", "1", 1000),
            call,
            copy("laptop", 3, "turn_end", "3", 1020),
        ]
        .map(|frame| if child { as_child(frame) } else { frame });
        let mut jobs = ingest
            .process_frames("laptop", &frames, 1020)
            .unwrap()
            .summaries
            .len();
        for time in [22_000, 40_000, 80_000] {
            jobs += ingest.tick(time).unwrap().summaries.len();
        }
        assert_eq!(jobs > 0, expected, "child: {child}");
        assert_eq!(shared(&ingest).activity.activity, ActivityState::Idle);
    }
}

const THREAD: &str = "0199c0de-aaaa-7222-8333-444455556666";
const OTHER: &str = "0199c0de-bbbb-7222-8333-444455556666";

/// A Codex turn end with its own tokens, in the given native session.
fn native(seq: i64, session: &str, id: &str, input: i64) -> TelemetryFrame {
    let mut frame = copy("laptop", seq, "turn_end", id, 1000);
    frame.session_id = session.into();
    frame.agent_id = format!("laptop:codex:{session}");
    frame.data.model = Some("local".into());
    frame.data.usage.as_mut().unwrap().input = input;
    frame
}
/// The same work as recorded by a T3 Code thread, or work only the thread has.
fn threaded(seq: i64, id: &str, input: i64, session: Option<&str>) -> TelemetryFrame {
    let mut frame = native(seq, THREAD, id, input);
    frame.harness = HarnessType::T3Code;
    frame.agent_id = format!("laptop:t3-code:{THREAD}");
    frame.event_type = "usage".into();
    frame.data.native_session = session.map(|session| NativeSession {
        harness: serde_json::from_value(serde_json::json!("codex")).unwrap(),
        session_id: session.into(),
    });
    frame
}
fn totals(ingest: &Ingestion, harness: &str, session: &str) -> (i64, f64) {
    let id = format!("laptop:{harness}:{session}");
    let activity = read::agent(ingest.connection(), &id, 1000)
        .unwrap()
        .activity;
    (activity.usage.input, total(&activity))
}
fn total(activity: &AgentActivity) -> f64 {
    activity.cost.as_ref().map_or(0.0, |cost| cost.total)
}
fn priced_ingester() -> Ingestion {
    let mut ingest = ingester();
    priced(&mut ingest);
    ingest
}

#[test]
fn work_in_a_thread_and_its_native_sessions_counts_once_in_any_order() {
    let frames = [
        native(0, SHARED, "1", 10),
        native(0, SHARED, "2", 20),
        native(0, OTHER, "1", 40),
        threaded(0, "t1", 10, Some(SHARED)),
        threaded(0, "t2", 20, Some(SHARED)),
        threaded(0, "t3", 40, Some(OTHER)),
        threaded(0, "t4", 80, None),
    ];
    let mut random = 11_u64;
    for round in 0..150 {
        let mut order: Vec<_> = (0..frames.len()).collect();
        for index in (1..order.len()).rev() {
            random = random
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            order.swap(index, (random >> 33) as usize % (index + 1));
        }
        let batch: Vec<_> = order
            .iter()
            .enumerate()
            .map(|(seq, index)| {
                let mut frame = frames[*index].clone();
                frame.seq = seq as i64 + 1;
                frame
            })
            .collect();
        let mut ingest = priced_ingester();
        // Alternate between one batch and one per event.
        if round % 2 == 0 {
            ingest.process_frames("laptop", &batch, 1000).unwrap();
        } else {
            for frame in batch {
                ingest.process_frames("laptop", &[frame], 1000).unwrap();
            }
        }
        assert_eq!(totals(&ingest, "codex", SHARED), (30, 15.0), "{order:?}");
        assert_eq!(totals(&ingest, "codex", OTHER), (40, 20.0), "{order:?}");
        assert_eq!(totals(&ingest, "t3-code", THREAD), (80, 40.0), "{order:?}");
        let id = format!("laptop:t3-code:{THREAD}");
        assert_eq!(
            read::events(ingest.connection(), &id, 100, 0, None, 1000)
                .unwrap()
                .len(),
            4,
            "every event of the thread is kept"
        );
        let agent = read::agent(ingest.connection(), &id, 1000).unwrap();
        assert_eq!(agent.linked_sessions.len(), 2);
        // A timer saves in-memory totals.
        ingest.tick(1000 + 1800 * 1000).unwrap();
        assert_eq!(totals(&ingest, "t3-code", THREAD), (80, 40.0), "{order:?}");
    }
}

#[test]
fn a_thread_counts_its_work_until_the_native_session_is_stored() {
    let mut ingest = priced_ingester();
    ingest
        .process_frames(
            "laptop",
            &[
                threaded(1, "t1", 10, Some(SHARED)),
                threaded(2, "t2", 80, None),
            ],
            1000,
        )
        .unwrap();
    assert_eq!(totals(&ingest, "t3-code", THREAD), (90, 45.0));

    // A failed batch leaves the totals and the link alone.
    ingest.connection().execute_batch("CREATE TRIGGER reject BEFORE UPDATE ON observer_cursors BEGIN SELECT RAISE(ABORT,'controlled failure'); END;").unwrap();
    assert!(
        ingest
            .process_frames("laptop", &[native(3, SHARED, "1", 10)], 1000)
            .is_err()
    );
    ingest
        .connection()
        .execute_batch("DROP TRIGGER reject")
        .unwrap();
    assert_eq!(totals(&ingest, "t3-code", THREAD), (90, 45.0));

    let batch = ingest
        .process_frames("laptop", &[native(3, SHARED, "1", 10)], 1000)
        .unwrap();
    assert_eq!(totals(&ingest, "t3-code", THREAD), (80, 40.0));
    // Dashboards learn the thread's new totals, after the updates that pair with an event.
    assert_eq!((batch.updates.len(), batch.events.len()), (2, 1));
    assert_eq!(batch.updates[1].harness, HarnessType::T3Code);
    assert_eq!(batch.updates[1].activity.usage.input, 80);
}

#[test]
fn an_edited_thread_event_is_accounted_once_before_and_after_the_native_session_arrives() {
    let edited = |seq, revision: &str, input| {
        let mut frame = threaded(seq, "t1", input, Some(SHARED));
        frame.source.as_mut().unwrap().revision = Some(revision.into());
        frame
    };
    let mut ingest = priced_ingester();
    ingest
        .process_frames(
            "laptop",
            &[
                edited(1, "a", 10),
                edited(2, "b", 12),
                threaded(3, "t2", 80, None),
            ],
            1000,
        )
        .unwrap();
    assert_eq!(totals(&ingest, "t3-code", THREAD), (92, 46.0));
    ingest
        .process_frames(
            "laptop",
            &[native(4, SHARED, "1", 12), edited(5, "c", 14)],
            1000,
        )
        .unwrap();
    assert_eq!(totals(&ingest, "t3-code", THREAD), (80, 40.0));
    let session = threaded(0, "", 0, Some(SHARED))
        .data
        .native_session
        .unwrap();
    let work = read::linked_session(
        ingest.connection(),
        &format!("laptop:t3-code:{THREAD}"),
        &session,
    )
    .unwrap()
    .unwrap();
    assert!(!work.is_counted);
    assert_eq!(
        (
            work.contribution.usage.unwrap().input,
            work.contribution.cost
        ),
        (14, 7.0)
    );
}

#[test]
fn a_link_by_an_id_that_could_repeat_is_ignored() {
    let mut ingest = priced_ingester();
    ingest
        .process_frames(
            "laptop",
            &[native(1, "42", "1", 10), threaded(2, "t1", 10, Some("42"))],
            1000,
        )
        .unwrap();
    assert_eq!(totals(&ingest, "t3-code", THREAD), (10, 5.0));
    let agent = read::agent(
        ingest.connection(),
        &format!("laptop:t3-code:{THREAD}"),
        1000,
    )
    .unwrap();
    assert!(agent.linked_sessions.is_empty());
}

#[test]
fn edits_that_change_a_link_keep_every_total_exact() {
    // Each step stores a session or a revision of one thread event with its current link.
    #[derive(Clone, Copy, Debug)]
    enum Step {
        Native(&'static str),
        Edit(Option<&'static str>, i64),
    }
    let links = [None, Some(SHARED), Some(OTHER)];
    let mut random = 23_u64;
    let mut next = |limit: usize| {
        random = random
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (random >> 33) as usize % limit
    };
    for _ in 0..200 {
        let steps: Vec<_> = (0..8)
            .map(|step| match next(4) {
                0 => Step::Native([SHARED, OTHER][next(2)]),
                _ => Step::Edit(links[next(3)], 10 + step),
            })
            .collect();
        let mut ingest = priced_ingester();
        // Other work in the same thread must never change.
        ingest
            .process_frames("laptop", &[threaded(1, "other", 1000, None)], 1000)
            .unwrap();
        let (mut stored, mut latest) = (Vec::new(), (None, 0));
        for (index, step) in steps.iter().enumerate() {
            let seq = index as i64 + 2;
            let frame = match *step {
                Step::Native(session) => {
                    stored.push(session);
                    native(seq, session, &index.to_string(), 1)
                }
                Step::Edit(link, input) => {
                    latest = (link, input);
                    let mut frame = threaded(seq, "edited", input, link);
                    frame.source.as_mut().unwrap().revision = Some(index.to_string());
                    frame
                }
            };
            ingest.process_frames("laptop", &[frame], 1000).unwrap();
            let (link, input) = latest;
            let is_repeated = link.is_some_and(|link| stored.contains(&link));
            let expected = 1000 + if is_repeated { 0 } else { input };
            assert_eq!(
                totals(&ingest, "t3-code", THREAD),
                (expected, expected as f64 / 2.0),
                "step {index} of {steps:?}"
            );
        }
    }
}

#[test]
fn a_thread_lists_only_the_sessions_its_events_still_link_to() {
    let edited = |seq, revision: &str, link| {
        let mut frame = threaded(seq, "edited", 10, link);
        frame.source.as_mut().unwrap().revision = Some(revision.into());
        frame
    };
    let mut ingest = priced_ingester();
    let mut send = |frame| {
        let batch = ingest.process_frames("laptop", &[frame], 1000).unwrap();
        let id = format!("laptop:t3-code:{THREAD}");
        let stored = read::agent(ingest.connection(), &id, 1000)
            .unwrap()
            .linked_sessions;
        assert_eq!(batch.updates[0].linked_sessions, stored);
        stored
            .into_iter()
            .map(|session| session.session_id)
            .collect::<Vec<_>>()
    };
    assert_eq!(send(threaded(1, "other", 0, Some(SHARED))), [SHARED]);
    assert_eq!(send(edited(2, "a", Some(OTHER))), [SHARED, OTHER]);
    // Another event still links to the first session.
    assert_eq!(send(edited(3, "b", Some(SHARED))), [SHARED]);
    assert_eq!(send(edited(4, "c", None)), [SHARED]);
}
