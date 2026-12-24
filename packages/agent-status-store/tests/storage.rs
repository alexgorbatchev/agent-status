use agent_common::types::*;
use agent_status_store::{open_reader, open_writer, read, write};

fn fixture() -> AgentState {
    AgentState {
        id: "env:claude-code:session".into(),
        session_id: "session".into(),
        harness: HarnessType::ClaudeCode,
        environment: EnvironmentInfo {
            id: "env".into(),
            label: "Local".into(),
            hostname: "host".into(),
            platform: "linux".into(),
            user: "user".into(),
            last_heartbeat_at: 1000,
            ..Default::default()
        },
        project: ProjectInfo {
            id: "project".into(),
            name: "Repository".into(),
            canonical_root: "/repo".into(),
        },
        workspace: WorkspaceInfo {
            branch: "main".into(),
            cwd: "/repo".into(),
            ..Default::default()
        },
        activity: AgentActivity {
            lifecycle: LifecycleState::Running,
            activity: ActivityState::Busy,
            title: "Working".into(),
            action: "Editing".into(),
            updated_at: 1000,
            first_started_at: 900,
            current_run: Some(RunInfo {
                id: "run".into(),
                pid: 42,
                harness_version: "1.0".into(),
                started_at: 900,
                ended_at: None,
            }),
            ..Default::default()
        },
        source_environments: vec!["env".into()],
        ..Default::default()
    }
}

#[test]
fn writer_converts_legacy_vacuum_mode_and_can_reclaim_pages() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("legacy.db");
    let mut legacy = open_writer(&path).unwrap();
    legacy
        .execute_batch("PRAGMA auto_vacuum=NONE; VACUUM;")
        .unwrap();
    let tx = legacy.transaction().unwrap();
    write::save_agent(&tx, &fixture()).unwrap();
    write::save_cursor(&tx, "env", 42).unwrap();
    tx.commit().unwrap();
    assert_eq!(
        legacy
            .pragma_query_value(None, "auto_vacuum", |row| row.get::<_, i64>(0))
            .unwrap(),
        0
    );
    drop(legacy);

    let writer = open_writer(&path).unwrap();
    let scalar = |pragma| {
        writer
            .pragma_query_value(None, pragma, |row| row.get::<_, i64>(0))
            .unwrap()
    };
    assert_eq!(scalar("auto_vacuum"), 2);
    assert_eq!(read::last_sequence(&writer, "env").unwrap(), 42);
    let wal = path.with_file_name("legacy.db-wal");
    assert!(
        std::fs::metadata(wal)
            .map(|meta| meta.len())
            .unwrap_or_default()
            == 0
    );
    writer
        .execute_batch(
            "CREATE TABLE ballast (v BLOB);
        WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<200)
        INSERT INTO ballast SELECT zeroblob(8192) FROM n;
        DROP TABLE ballast;",
        )
        .unwrap();
    let before = scalar("page_count");
    assert!(scalar("freelist_count") > 0);
    writer.execute_batch("PRAGMA incremental_vacuum;").unwrap();
    assert!(scalar("page_count") < before);
}

#[test]
fn native_transactions_round_trip_optional_fields_and_read_only_access() {
    let dir = tempfile::tempdir_in(".tmp").unwrap();
    let path = dir.path().join("nested/state.sqlite");
    let mut db = open_writer(&path).unwrap();
    let mut agent = fixture();
    agent.activity.summary = Some("Recap".into());
    agent.activity.summary_updated_at = Some(1000);
    agent.activity.model = Some("model".into());
    agent.activity.context_window = Some(200_000);
    agent.activity.context_fullness = Some(0.0);
    agent.activity.cost = Some(CostInfo {
        currency: "USD".into(),
        total: 0.0,
        is_estimated: false,
    });
    agent.activity.active_tool_started_at = Some(1000);
    agent.activity.active_tool = Some("Read".into());
    agent.activity.question = Some(String::new());
    agent.activity.has_unseen_completion = Some(true);
    agent.activity.completed_at = Some(1000);
    let tx = db.transaction().unwrap();
    write::save_agent(&tx, &agent).unwrap();
    write::save_cursor(&tx, "env", 10).unwrap();
    tx.commit().unwrap();
    assert_eq!(read::agent(&db, &agent.id, 1000).unwrap(), agent);
    assert_eq!(read::last_sequence(&db, "env").unwrap(), 10);
    let reader = open_reader(&path).unwrap();
    assert_eq!(
        read::agents(&reader, &read::AgentFilter::default(), 1000).unwrap(),
        vec![agent.clone()]
    );
    assert!(reader.execute("DELETE FROM agents", []).is_err());
    let tx = db.transaction().unwrap();
    write::dismiss_completion(&tx, &agent.id).unwrap();
    write::set_visibility(&tx, &agent.id, true, Some(2000), 2000).unwrap();
    tx.commit().unwrap();
    let stored = read::agent(&db, &agent.id, 2000).unwrap();
    assert!(stored.is_hidden);
    assert_eq!(stored.activity.completed_at, None);
    assert_eq!(stored.activity.summary, agent.activity.summary);
    let tx = db.transaction().unwrap();
    write::end_current_run(&tx, &agent.id, 2100).unwrap();
    tx.commit().unwrap();
    assert_eq!(
        read::agent(&db, &agent.id, 2100)
            .unwrap()
            .activity
            .lifecycle,
        LifecycleState::Exited
    );
}

#[test]
fn telemetry_usage_and_cursor_commit_or_roll_back_together() {
    let mut db = open_writer(":memory:").unwrap();
    let agent = fixture();
    let frame = TelemetryFrame {
        agent_id: agent.id.clone(),
        env_id: "env".into(),
        harness: agent.harness.clone(),
        event_type: "tool_call".into(),
        timestamp: 1000,
        data: EventData {
            tool_name: Some("Skill".into()),
            tool_call_id: Some("call".into()),
            tool_input: Some(serde_json::Map::from_iter([(
                "skill".into(),
                "review".into(),
            )])),
            ..Default::default()
        },
        ..Default::default()
    };
    let tx = db.transaction().unwrap();
    write::save_agent(&tx, &agent).unwrap();
    tx.commit().unwrap();
    db.execute_batch("CREATE TRIGGER fail_usage BEFORE INSERT ON usage_observations BEGIN SELECT RAISE(FAIL,'blocked'); END").unwrap();
    {
        let tx = db.transaction().unwrap();
        assert!(write::record_event(&tx, &frame, &Default::default()).is_err());
        write::save_cursor(&tx, "env", 10).unwrap();
    }
    assert_eq!(read::last_sequence(&db, "env").unwrap(), 0);
    assert!(
        read::events(&db, &agent.id, 100, 0, None, 1000)
            .unwrap()
            .is_empty()
    );
    db.execute_batch("DROP TRIGGER fail_usage").unwrap();
    let tx = db.transaction().unwrap();
    for _ in 0..3 {
        write::record_event(&tx, &frame, &Default::default()).unwrap();
    }
    write::save_cursor(&tx, "env", 10).unwrap();
    tx.commit().unwrap();
    assert_eq!(
        read::usage(&db, &agent.id, 1000).unwrap().skills[0].count,
        1
    );
    let tx = db.transaction().unwrap();
    write::prune(&tx, 2000, 0).unwrap();
    tx.commit().unwrap();
    assert!(
        read::events(&db, &agent.id, 100, 0, None, 1000)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        read::usage(&db, &agent.id, 1000).unwrap().skills[0].count,
        1
    );
}

#[test]
fn ended_referenced_runs_are_exited_and_filtered_consistently() {
    let mut db = open_writer(":memory:").unwrap();
    let agent = fixture();
    let tx = db.transaction().unwrap();
    write::save_agent(&tx, &agent).unwrap();
    tx.commit().unwrap();
    db.execute("UPDATE runs SET ended_at=2000", []).unwrap();
    assert_eq!(
        read::agent(&db, &agent.id, 2000)
            .unwrap()
            .activity
            .lifecycle,
        LifecycleState::Exited
    );
    assert!(
        read::agents(
            &db,
            &read::AgentFilter {
                lifecycle: Some(LifecycleState::Running),
                ..Default::default()
            },
            2000
        )
        .unwrap()
        .is_empty()
    );
    assert_eq!(
        read::agents(
            &db,
            &read::AgentFilter {
                lifecycle: Some(LifecycleState::Exited),
                ..Default::default()
            },
            2000
        )
        .unwrap()
        .len(),
        1
    );
    let tx = db.transaction().unwrap();
    assert_eq!(read::status(&tx, 2000).unwrap().active_agent_count, 0);
}

#[test]
fn historical_attention_fixtures_match_native_snapshot_queries() {
    let fixtures: Vec<serde_json::Value> =
        serde_json::from_str(include_str!("fixtures/attention.json")).unwrap();
    for case in fixtures {
        let mut db = open_writer(":memory:").unwrap();
        let mut agent = fixture();
        agent.activity.lifecycle = serde_json::from_value(case["lifecycle"].clone()).unwrap();
        agent.activity.activity = serde_json::from_value(case["activity"].clone()).unwrap();
        agent.activity.updated_at = case["updatedAt"].as_i64().unwrap();
        agent.activity.active_tool = case["activeTool"].as_str().map(str::to_owned);
        agent.activity.active_tool_started_at = case["activeToolStartedAt"].as_i64();
        agent.activity.rate_limit_reset_at = case["rateLimitResetAt"].as_i64();
        agent.activity.retry_after_seconds = case["retryAfterSeconds"].as_i64();
        agent.environment.last_heartbeat_at = case["environmentLastHeartbeatAt"].as_i64().unwrap();
        if agent.activity.lifecycle == LifecycleState::Exited {
            agent.activity.current_run = None;
        }
        let tx = db.transaction().unwrap();
        write::save_agent(&tx, &agent).unwrap();
        let status = read::status(&tx, case["nowMs"].as_i64().unwrap()).unwrap();
        assert_eq!(
            status.requires_attention_count > 0,
            case["expectedRequiresAttention"].as_bool().unwrap(),
            "{}",
            case["name"]
        );
    }
}

#[test]
fn filters_groups_environment_updates_and_missing_agent_errors() {
    let mut db = open_writer(":memory:").unwrap();
    let mut first = fixture();
    first.activity.cost = Some(CostInfo {
        currency: "USD".into(),
        total: 1.5,
        is_estimated: false,
    });
    let mut second = first.clone();
    second.id = "second".into();
    second.environment.id = "other".into();
    second.environment.label = "Other".into();
    second.activity.current_run = Some(RunInfo {
        id: "second-run".into(),
        ended_at: Some(2000),
        ..Default::default()
    });
    second.activity.updated_at = 2000;
    second.activity.activity = ActivityState::Idle;
    second.is_hidden = true;
    let tx = db.transaction().unwrap();
    write::save_agent(&tx, &first).unwrap();
    write::save_agent(&tx, &second).unwrap();
    write::heartbeat(&tx, "env", 3000).unwrap();
    write::dropped_frames(&tx, "env", 3).unwrap();
    write::dropped_frames(&tx, "env", 2).unwrap();
    write::save_cursor(&tx, "env", 20).unwrap();
    write::save_cursor(&tx, "env", 0).unwrap();
    assert!(matches!(
        write::set_visibility(&tx, "missing", true, None, 1),
        Err(agent_status_store::Error::NotFound)
    ));
    assert!(matches!(
        write::dismiss_completion(&tx, "missing"),
        Err(agent_status_store::Error::NotFound)
    ));
    write::end_current_run(&tx, "missing", 1).unwrap();
    write::end_current_run(&tx, "second", 1).unwrap();
    tx.commit().unwrap();
    assert_eq!(read::last_sequence(&db, "env").unwrap(), 0);
    assert_eq!(
        db.query_row(
            "SELECT dropped_frames FROM environments WHERE id='env'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        5
    );
    assert_eq!(
        read::environments(&db, 4000).unwrap()[0].last_heartbeat_at,
        3000
    );
    assert!(
        read::environments(&db, 40000)
            .unwrap()
            .iter()
            .all(|e| e.is_stale)
    );
    let filter = read::AgentFilter {
        project: Some("project".into()),
        environment: Some("env".into()),
        lifecycle: Some(LifecycleState::Running),
        activity: Some(ActivityState::Busy),
        hidden: Some(false),
        live_since: None,
    };
    assert_eq!(read::agents(&db, &filter, 4000).unwrap().len(), 1);
    let groups = read::projects(&db, 4000).unwrap();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].agents[0].id, "second");
    assert_eq!(groups[0].active_agent_count, 1);
    assert_eq!(groups[0].total_cost, 3.0);
    assert!(matches!(
        read::agent(&db, "missing", 4000),
        Err(agent_status_store::Error::NotFound)
    ));
    assert!(matches!(
        read::usage(&db, "missing", 4000),
        Err(agent_status_store::Error::NotFound)
    ));
    first.environment.platform = "darwin".into();
    first.environment.user = "new-user".into();
    first.activity.first_started_at = 9999;
    first.activity.current_run.as_mut().unwrap().ended_at = Some(5000);
    let tx = db.transaction().unwrap();
    write::save_agent(&tx, &first).unwrap();
    tx.commit().unwrap();
    let stored = read::agent(&db, &first.id, 4000).unwrap();
    assert_eq!(stored.environment.platform, "darwin");
    assert_eq!(stored.environment.user, "new-user");
    assert_eq!(stored.activity.first_started_at, 900);
    assert_eq!(stored.activity.lifecycle, LifecycleState::Exited);
    let tx = db.transaction().unwrap();
    write::prune(&tx, 0, 3000).unwrap();
    tx.commit().unwrap();
    assert!(
        read::agents(&db, &Default::default(), 4000)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        db.query_row("SELECT COUNT(*) FROM runs", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
}

#[test]
fn events_paginate_filter_metadata_and_preserve_usage_after_log_pruning() {
    let mut db = open_writer(":memory:").unwrap();
    let agent = fixture();
    let tx = db.transaction().unwrap();
    write::save_agent(&tx, &agent).unwrap();
    let mut ids = Vec::new();
    for (index, (event, tool, text)) in [
        ("tool_call", "Skill", ""),
        (
            "turn_start",
            "",
            "<command-name>/review</command-name>\n<command-message>review</command-message>",
        ),
        ("tool_call", "mcp__github__list_issues", ""),
    ]
    .into_iter()
    .enumerate()
    {
        let frame = TelemetryFrame {
            agent_id: agent.id.clone(),
            harness: agent.harness.clone(),
            subagent_id: Some(format!("sub{index}")),
            event_type: event.into(),
            timestamp: 1000 + index as i64,
            data: EventData {
                tool_name: Some(tool.into()),
                tool_call_id: Some(format!("call{index}")),
                content: Some(text.into()),
                tool_input: Some(serde_json::Map::from_iter([(
                    "skill".into(),
                    "review".into(),
                )])),
                ..Default::default()
            },
            ..Default::default()
        };
        ids.push(write::record_event(&tx, &frame, &Default::default()).unwrap());
    }
    tx.commit().unwrap();
    let all = read::events(&db, &agent.id, 0, 0, None, 2000).unwrap();
    assert_eq!(all.len(), 3);
    assert_eq!(all[0].seq, ids[2]);
    assert_eq!(all[0].pid, 42);
    assert_eq!(all[0].project, agent.project);
    assert_eq!(
        read::events(&db, &agent.id, 1, ids[2], None, 2000).unwrap()[0].seq,
        ids[1]
    );
    assert_eq!(
        read::events(&db, &agent.id, 10000, 0, Some("sub0"), 2000)
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        read::events(&db, &agent.id, 10, 0, Some(""), 2000)
            .unwrap()
            .len(),
        3
    );
    assert_eq!(
        read::distinct_subagents(&db, &agent.id).unwrap(),
        ["sub0", "sub1", "sub2"]
    );
    let report = read::usage(&db, &agent.id, 2000).unwrap();
    assert_eq!(report.skills[0].name, "review");
    assert_eq!(report.commands[0].name, "/review");
    assert_eq!(report.mcp[0].server, "github");
    assert_eq!(report.mcp[0].name, "list_issues");
    assert_eq!(report.mcp[0].operation, "invoke");
    db.execute(
        "UPDATE telemetry_events SET data_json='' WHERE id=?",
        [ids[0]],
    )
    .unwrap();
    assert_eq!(
        read::events(&db, &agent.id, 10, 0, Some("sub0"), 2000).unwrap()[0].data,
        EventData::default()
    );
    db.execute(
        "UPDATE telemetry_events SET data_json='{' WHERE id=?",
        [ids[0]],
    )
    .unwrap();
    assert!(matches!(
        read::events(&db, &agent.id, 10, 0, None, 2000),
        Err(agent_status_store::Error::Json(_))
    ));
    db.execute("UPDATE agents SET active_subagents='{'", [])
        .unwrap();
    assert!(matches!(
        read::agent(&db, &agent.id, 2000),
        Err(agent_status_store::Error::Json(_))
    ));
}

const SHA256_AST_FIRST: &str = "a0655a8ec1c48aacef888f40a5f282d211cc5b75a32978f2c46bbd493bd68740";

#[test]
fn ingest_tokens_store_digests_order_revoke_idempotently_and_survive_pruning() {
    let dir = tempfile::tempdir_in(".tmp").unwrap();
    let path = dir.path().join("tokens.sqlite");
    let mut db = open_writer(&path).unwrap();
    let tx = db.transaction().unwrap();
    let first = write::create_ingest_token(&tx, "b", "devbox", "ast_first", 1000).unwrap();
    write::create_ingest_token(&tx, "a", "laptop", "ast_second", 1000).unwrap();
    write::create_ingest_token(&tx, "c", "server", "ast_third", 2000).unwrap();
    tx.commit().unwrap();
    assert_eq!(
        first,
        IngestToken {
            id: "b".into(),
            label: "devbox".into(),
            created_at: 1000,
            last_used_at: None,
            revoked_at: None,
        }
    );
    let stored: Vec<u8> = db
        .query_row(
            "SELECT token_hash FROM ingest_tokens WHERE id='b'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    // SHA-256("ast_first"), computed independently of the implementation.
    assert_eq!(
        stored
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
        SHA256_AST_FIRST
    );
    let duplicate = db.transaction().unwrap();
    assert!(write::create_ingest_token(&duplicate, "d", "copy", "ast_first", 3000).is_err());
    drop(duplicate);

    let reader = open_reader(&path).unwrap();
    let ids: Vec<String> = read::ingest_tokens(&reader)
        .unwrap()
        .into_iter()
        .map(|token| token.id)
        .collect();
    assert_eq!(ids, ["c", "a", "b"]);
    assert_eq!(
        read::active_ingest_token(&reader, "ast_second")
            .unwrap()
            .unwrap()
            .id,
        "a"
    );
    assert_eq!(
        read::active_ingest_token(&reader, "ast_unknown").unwrap(),
        None
    );

    let tx = db.transaction().unwrap();
    write::touch_ingest_token(&tx, "a", 2500).unwrap();
    let revoked = write::revoke_ingest_token(&tx, "a", 3000).unwrap();
    assert_eq!(revoked.revoked_at, Some(3000));
    assert_eq!(revoked.last_used_at, Some(2500));
    assert_eq!(
        write::revoke_ingest_token(&tx, "a", 4000)
            .unwrap()
            .revoked_at,
        Some(3000)
    );
    for result in [
        write::revoke_ingest_token(&tx, "missing", 4000).map(|_| ()),
        write::touch_ingest_token(&tx, "missing", 4000),
    ] {
        assert!(matches!(
            result,
            Err(agent_status_store::Error::TokenNotFound)
        ));
    }
    write::prune(&tx, i64::MAX, i64::MAX).unwrap();
    tx.commit().unwrap();
    assert_eq!(
        read::active_ingest_token(&reader, "ast_second").unwrap(),
        None
    );
    assert_eq!(read::ingest_tokens(&reader).unwrap().len(), 3);
    let mut active = read::active_ingest_token_digests(&reader).unwrap();
    active.sort_by(|left, right| left.1.cmp(&right.1));
    assert_eq!(
        active,
        [
            (agent_status_store::token_hash("ast_first"), "b".to_owned()),
            (agent_status_store::token_hash("ast_third"), "c".to_owned()),
        ]
    );
    assert!(matches!(
        read::ingest_token(&reader, "missing"),
        Err(agent_status_store::Error::TokenNotFound)
    ));
    assert!(reader.execute("DELETE FROM ingest_tokens", []).is_err());
}

#[test]
fn literal_paths_missing_readers_and_filesystem_failures_are_native_errors() {
    let dir = tempfile::tempdir_in(".tmp").unwrap();
    let path = dir.path().join("literal?mode=ro#state.sqlite");
    let db = open_writer(&path).unwrap();
    assert!(path.exists());
    assert!(open_reader(&path).is_ok());
    assert!(matches!(
        open_reader(dir.path().join("missing")),
        Err(agent_status_store::Error::Sql(_))
    ));
    assert!(!dir.path().join("missing").exists());
    drop(db);
    assert!(matches!(
        open_writer(path.join("not-a-directory/state")),
        Err(agent_status_store::Error::Io(_))
    ));
}

#[test]
fn a_new_revision_replaces_its_event_and_old_revisions_stay_recognized() {
    let mut db = open_writer(":memory:").unwrap();
    let agent = fixture();
    let frame = |revision: Option<&str>| TelemetryFrame {
        agent_id: agent.id.clone(),
        harness: agent.harness.clone(),
        event_type: "tool_call".into(),
        timestamp: 1000,
        data: EventData {
            tool_name: Some("Skill".into()),
            tool_call_id: Some("call".into()),
            tool_input: Some(serde_json::Map::from_iter([(
                "skill".into(),
                revision.unwrap_or("plain").into(),
            )])),
            ..Default::default()
        },
        source: Some(EventSource {
            id: if revision.is_some() {
                "edited"
            } else {
                "fixed"
            }
            .into(),
            revision: revision.map(Into::into),
            updated_at: None,
        }),
        ..Default::default()
    };
    let contribution = write::Contribution {
        usage: Some(TokenUsage {
            input: 3,
            ..Default::default()
        }),
        cost: 0.5,
    };
    let tx = db.transaction().unwrap();
    write::save_agent(&tx, &agent).unwrap();
    assert_eq!(read::event_source(&tx, &frame(None)).unwrap(), None);
    write::record_event(&tx, &frame(None), &Default::default()).unwrap();
    let first = write::record_event(&tx, &frame(Some("one")), &contribution).unwrap();
    let pending = read::event_source(&tx, &frame(Some("two")))
        .unwrap()
        .unwrap();
    assert!(!pending.is_duplicate);
    assert_eq!(pending.contribution, contribution);
    let second = write::record_event(&tx, &frame(Some("two")), &Default::default()).unwrap();
    assert_eq!(first, second);
    for sent in [None, Some("one"), Some("two")] {
        let stored = read::event_source(&tx, &frame(sent)).unwrap().unwrap();
        assert!(stored.is_duplicate, "{sent:?}");
    }
    let mut child = frame(None);
    child.subagent_id = Some("child".into());
    assert_eq!(read::event_source(&tx, &child).unwrap(), None);
    child.source = None;
    assert_eq!(read::event_source(&tx, &child).unwrap(), None);
    tx.commit().unwrap();
    let skills: Vec<_> = read::usage(&db, &agent.id, 1000)
        .unwrap()
        .skills
        .into_iter()
        .map(|entry| entry.name)
        .collect();
    assert!(
        skills.len() == 2 && skills.contains(&"two".into()),
        "{skills:?}"
    );

    let tx = db.transaction().unwrap();
    write::prune(&tx, i64::MAX, 0).unwrap();
    assert!(
        read::event_source(&tx, &frame(Some("one")))
            .unwrap()
            .unwrap()
            .is_duplicate
    );
    let replacement = write::record_event(&tx, &frame(Some("three")), &contribution).unwrap();
    assert!(replacement > second);
    write::prune(&tx, 0, i64::MAX).unwrap();
    tx.commit().unwrap();
    for table in ["event_sources", "superseded_revisions"] {
        let rows: i64 = db
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(rows, 0, "{table}");
    }
}

#[test]
fn live_views_leave_out_agents_without_a_recent_update_even_with_an_open_run() {
    let mut db = open_writer(":memory:").unwrap();
    let now = read::LIVE_WINDOW_MS + 10_000;
    let tx = db.transaction().unwrap();
    for (id, updated_at, running) in [
        ("recent", 10_000, true),
        ("expired", 9_999, false),
        ("abandoned", 9_999, true),
        ("imported", 10_000, false),
    ] {
        let mut agent = fixture();
        agent.id = id.into();
        agent.session_id = id.into();
        agent.activity.updated_at = updated_at;
        agent.activity.cost = Some(CostInfo {
            total: 1.0,
            ..Default::default()
        });
        agent.activity.current_run = running.then(|| RunInfo {
            id: format!("{id}-run"),
            pid: 1,
            started_at: 1,
            ..Default::default()
        });
        write::save_agent(&tx, &agent).unwrap();
    }
    let status = read::status(&tx, now).unwrap();
    assert_eq!(
        (status.active_agent_count, status.total_fleet_spend),
        (1, 1.0)
    );
    tx.commit().unwrap();
    let ids = |agents: Vec<AgentState>| agents.into_iter().map(|a| a.id).collect::<Vec<_>>();
    let live = read::AgentFilter {
        live_since: read::live_since(now),
        ..Default::default()
    };
    assert_eq!(ids(read::agents(&db, &live, now).unwrap()), ["recent"]);
    let groups = read::projects(&db, now).unwrap();
    assert_eq!(groups.iter().map(|g| g.agents.len()).sum::<usize>(), 1);
    assert_eq!(
        read::agents(&db, &Default::default(), now).unwrap().len(),
        4
    );
    assert_eq!(read::agent(&db, "expired", now).unwrap().id, "expired");
}

#[test]
fn retention_mode_is_saved_and_an_unknown_value_is_an_error() {
    let mut db = open_writer(":memory:").unwrap();
    assert_eq!(read::retention(&db).unwrap(), None);
    for mode in [Retention::Archival, Retention::Observation] {
        let tx = db.transaction().unwrap();
        write::save_retention(&tx, mode).unwrap();
        tx.commit().unwrap();
        assert_eq!(read::retention(&db).unwrap(), Some(mode));
    }
    db.execute("UPDATE settings SET value='forever'", [])
        .unwrap();
    assert!(read::retention(&db).is_err());
}

#[test]
fn a_shared_session_lists_its_suppliers_open_copies_and_credentials_by_environment() {
    let mut db = open_writer(":memory:").unwrap();
    let mut agent = fixture();
    agent.harness = HarnessType::Codex;
    agent.session_id = "0199c0de-1111-7222-8333-444455556666".into();
    let server = EnvironmentInfo {
        id: "server".into(),
        platform: "linux".into(),
        last_heartbeat_at: 1000,
        ..Default::default()
    };
    let frame = |timestamp| TelemetryFrame {
        env_id: "server".into(),
        harness: HarnessType::Codex,
        session_id: agent.session_id.clone(),
        event_type: "run_started".into(),
        timestamp,
        ..Default::default()
    };
    let tx = db.transaction().unwrap();
    assert_eq!(read::shared_session(&tx, &frame(1)).unwrap(), None);
    write::save_agent(&tx, &agent).unwrap();
    assert_eq!(
        read::shared_session(&tx, &frame(1)).unwrap().as_deref(),
        Some(agent.id.as_str())
    );
    let mut short = frame(1);
    short.session_id = "session".into();
    assert_eq!(read::shared_session(&tx, &short).unwrap(), None);

    write::add_session_source(&tx, &agent.id, &server).unwrap();
    write::add_session_source(&tx, &agent.id, &server).unwrap();
    assert_eq!(
        read::agent(&tx, &agent.id, 1000)
            .unwrap()
            .source_environments,
        ["env", "server"]
    );
    let open = |tx: &rusqlite::Transaction<'_>, environment: &str, now| {
        read::open_copy(tx, &agent.id, environment, now).unwrap()
    };
    assert_eq!(open(&tx, "env", 1000), None);
    write::save_copy(&tx, &agent.id, "server", write::Copy::Open(&frame(5))).unwrap();
    let found = open(&tx, "env", 1000).unwrap();
    assert_eq!(
        (found.timestamp, found.environment.last_heartbeat_at),
        (5, 1000)
    );
    assert_eq!(open(&tx, "server", 1000), None);
    assert_eq!(
        open(&tx, "env", 100_000),
        None,
        "the machine stopped reporting"
    );
    assert!(!read::has_closed_copy(&tx, &agent.id, "server").unwrap());
    write::save_copy(&tx, &agent.id, "server", write::Copy::Closed).unwrap();
    assert_eq!(open(&tx, "env", 1000), None);
    assert!(read::has_closed_copy(&tx, &agent.id, "server").unwrap());
    write::save_copy(&tx, &agent.id, "server", write::Copy::Unknown).unwrap();
    assert!(!read::has_closed_copy(&tx, &agent.id, "server").unwrap());

    for (id, secret) in [("a", "one"), ("b", "two")] {
        write::create_ingest_token(&tx, id, id, secret, 1).unwrap();
    }
    assert!(write::bind_focus_token(&tx, &agent.id, "a").unwrap());
    agent.environment = server.clone();
    write::save_agent(&tx, &agent).unwrap();
    assert_eq!(read::focus_token(&tx, &agent.id).unwrap(), None);
    assert!(write::bind_focus_token(&tx, &agent.id, "b").unwrap());
    agent.environment = fixture().environment;
    write::save_agent(&tx, &agent).unwrap();
    assert_eq!(
        read::focus_token(&tx, &agent.id).unwrap().as_deref(),
        Some("a")
    );
    assert!(!write::bind_focus_token(&tx, &agent.id, "b").unwrap());
    tx.commit().unwrap();
}

#[test]
fn linked_work_is_found_from_either_side_and_deleted_with_its_agent() {
    let mut db = open_writer(":memory:").unwrap();
    let agent = fixture();
    let session: NativeSession =
        serde_json::from_value(serde_json::json!({"harness":"codex","sessionId":"native"}))
            .unwrap();
    let mut work = read::LinkedWork {
        contribution: write::Contribution {
            usage: Some(TokenUsage {
                input: 3,
                ..Default::default()
            }),
            cost: 0.5,
        },
        is_counted: true,
    };
    let tx = db.transaction().unwrap();
    write::save_agent(&tx, &agent).unwrap();
    assert!(!read::has_session(&tx, &session).unwrap());
    assert_eq!(
        read::linked_session(&tx, &agent.id, &session).unwrap(),
        None
    );
    write::save_linked_session(&tx, &agent.id, &session, &work).unwrap();
    let counted = |tx: &rusqlite::Transaction<'_>| {
        read::counted_links(tx, &HarnessType::Codex, "native").unwrap()
    };
    assert_eq!(counted(&tx), [(agent.id.clone(), work.clone())]);
    work.is_counted = false;
    write::save_linked_session(&tx, &agent.id, &session, &work).unwrap();
    assert!(counted(&tx).is_empty());
    assert_eq!(
        read::linked_session(&tx, &agent.id, &session).unwrap(),
        Some(work)
    );
    assert_eq!(
        read::agent(&tx, &agent.id, 1000).unwrap().linked_sessions,
        [session]
    );
    let mut native = fixture();
    native.id = "native".into();
    native.session_id = "native".into();
    native.harness = HarnessType::Codex;
    write::save_agent(&tx, &native).unwrap();
    write::prune(&tx, 0, i64::MAX).unwrap();
    tx.commit().unwrap();
    let rows: i64 = db
        .query_row("SELECT COUNT(*) FROM linked_sessions", [], |row| row.get(0))
        .unwrap();
    assert_eq!(rows, 0);
}

#[test]
fn removing_events_without_a_source_leaves_what_the_other_events_add() {
    let mut db = open_writer(":memory:").unwrap();
    let agent = fixture();
    let native = NativeSession {
        harness: serde_json::from_value(serde_json::json!("codex")).unwrap(),
        session_id: "native".into(),
    };
    let event = |id: &str, kind: &str, link: Option<&NativeSession>| {
        let mut frame = TelemetryFrame {
            agent_id: agent.id.clone(),
            session_id: agent.session_id.clone(),
            harness: agent.harness.clone(),
            event_type: kind.into(),
            timestamp: 1,
            source: (!id.is_empty()).then(|| EventSource {
                id: id.into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        frame.data.native_session = link.cloned();
        frame
    };
    let added = |amount: i64| write::Contribution {
        usage: Some(TokenUsage {
            input: amount,
            output: amount,
            total: 2 * amount,
            ..Default::default()
        }),
        cost: amount as f64,
    };
    let tx = db.transaction().unwrap();
    write::save_agent(&tx, &agent).unwrap();
    write::record_event(&tx, &event("", "run_started", None), &added(0)).unwrap();
    write::record_event(&tx, &event("1", "turn_end", None), &added(3)).unwrap();
    write::record_event(&tx, &event("2", "turn_start", None), &Default::default()).unwrap();
    assert!(!read::has_unsourced(&tx, &agent.id).unwrap());
    // The native session counts this one.
    write::record_event(&tx, &event("3", "usage", Some(&native)), &added(50)).unwrap();
    let work = read::LinkedWork::default();
    write::save_linked_session(&tx, &agent.id, &native, &work).unwrap();
    write::record_event(&tx, &event("", "turn_end", None), &added(100)).unwrap();
    assert!(read::has_unsourced(&tx, &agent.id).unwrap());
    assert!(!read::has_unsourced(&tx, "missing").unwrap());

    assert_eq!(write::remove_unsourced(&tx, &agent.id).unwrap(), added(3));
    assert!(!read::has_unsourced(&tx, &agent.id).unwrap());
    let left = read::events(&tx, &agent.id, 10, 0, None, 1).unwrap();
    let kinds: Vec<_> = left.iter().map(|event| event.event_type.as_str()).collect();
    assert_eq!(kinds, ["usage", "turn_start", "turn_end", "run_started"]);
}

#[test]
fn an_expired_event_is_stored_again_only_in_the_revision_that_was_counted() {
    let mut db = open_writer(":memory:").unwrap();
    let agent = fixture();
    let event = |revision: &str| TelemetryFrame {
        agent_id: agent.id.clone(),
        event_type: "turn_start".into(),
        timestamp: 1,
        source: Some(EventSource {
            id: "1".into(),
            revision: Some(revision.into()),
            updated_at: None,
        }),
        ..Default::default()
    };
    let tx = db.transaction().unwrap();
    write::save_agent(&tx, &agent).unwrap();
    write::record_event(&tx, &event("new"), &Default::default()).unwrap();
    let count = || read::events(&tx, &agent.id, 10, 0, None, 1).unwrap().len();
    let restore = |revision: &str| {
        let frame = event(revision);
        let stored = read::event_source(&tx, &frame).unwrap().unwrap();
        write::restore_event(&tx, &frame, &stored).unwrap();
    };
    restore("new");
    assert_eq!(count(), 1);
    write::prune(&tx, 2, 0).unwrap();
    assert_eq!(count(), 0);
    restore("old");
    assert_eq!(count(), 0);
    restore("new");
    restore("new");
    assert_eq!(count(), 1);
}
