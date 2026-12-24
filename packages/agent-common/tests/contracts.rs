use agent_common::{focus, models, types::*, usage};
use serde_json::json;

#[test]
fn terminal_focus_messages_negotiate_without_changing_legacy_wire_shapes() {
    let hello: ObserverMessage = serde_json::from_value(json!({"type":"hello"})).unwrap();
    assert!(!hello.herdr_focus_v1);
    assert!(
        serde_json::to_value(hello)
            .unwrap()
            .get("herdrFocusV1")
            .is_none()
    );
    let request = json!({"type":"herdr_focus_request","focusRequest":{
        "sequence":1,"runId":"a-run","session":{"sessionId":"a-session","harness":"codex","pid":42},"expiresAt":9000
    }});
    let decoded: IngesterMessage = serde_json::from_value(request.clone()).unwrap();
    let focus_request = decoded.focus_request.as_ref().unwrap();
    assert_eq!(focus_request.process_started_at, None);
    assert_eq!(
        focus_request.session.agent_id("a-machine"),
        "a-machine:codex:a-session"
    );
    assert!(focus_request.session.valid());
    assert_eq!(serde_json::to_value(decoded).unwrap(), request);

    let mut invalid = focus::Session {
        session_id: "a".repeat(257),
        harness: HarnessType::Codex,
        pid: 42,
    };
    assert!(!invalid.valid());
    invalid.session_id.pop();
    assert!(invalid.valid());
    invalid.harness = HarnessType::Unknown("future-harness".into());
    assert!(!invalid.valid());
    invalid.pid = i64::from(i32::MAX) + 1;
    invalid.harness = HarnessType::Codex;
    assert!(!invalid.valid());
}

#[test]
fn antigravity_uses_the_canonical_wire_harness() {
    let frame: TelemetryFrame = serde_json::from_value(json!({"harness":"agy"})).unwrap();
    assert_eq!(frame.harness, HarnessType::Agy);
    assert_eq!(serde_json::to_value(frame).unwrap()["harness"], "agy");
}

#[test]
fn snapshots_preserve_required_empty_arrays_and_roundtrip_data() {
    let event: ServerEvent = serde_json::from_value(json!({"type":"snapshot","at":100})).unwrap();
    let wire = serde_json::to_value(&event).unwrap();
    assert_eq!(wire["agents"], json!([]));
    assert_eq!(wire["environments"], json!([]));
    let event: ServerEvent = serde_json::from_value(
        json!({"type":"agent_upsert","at":101,"agent":{"id":"a","harness":"pi"}}),
    )
    .unwrap();
    let wire = serde_json::to_value(&event).unwrap();
    assert!(wire.get("agents").is_none());
    assert_eq!(wire["agent"]["harness"], "pi");
    assert_eq!(serde_json::from_value::<ServerEvent>(wire).unwrap(), event);
}

#[test]
fn completion_wire_precedence_and_unknown_string_tags_are_preserved() {
    let activity: AgentActivity = serde_json::from_value(json!({"lifecycle":"RUNNING","activity":"RATE_LIMITED","hasUnseenCompletion":false,"has_unseen_completion":true,"completedAt":111,"completed_at":222,"rateLimitResetAt":123,"retryAfterSeconds":30})).unwrap();
    assert_eq!(activity.has_unseen_completion, Some(false));
    assert_eq!(activity.completed_at, Some(111));
    assert_eq!(activity.retry_after_seconds, Some(30));
    let activity: AgentActivity =
        serde_json::from_value(json!({"has_unseen_completion":true,"completed_at":222})).unwrap();
    assert_eq!(activity.has_unseen_completion, Some(true));
    assert_eq!(activity.completed_at, Some(222));
    let state: AgentState = serde_json::from_value(
        json!({"harness":"future-harness","activity":{"activity":"FUTURE"}}),
    )
    .unwrap();
    assert_eq!(state.harness.as_str(), "future-harness");
    assert_eq!(
        serde_json::to_value(state).unwrap()["activity"]["activity"],
        "FUTURE"
    );
    assert!(serde_json::from_value::<AgentActivity>(json!({"lifecycle":123})).is_err());
}

#[test]
fn observed_skill_invocations_are_deduplicated_by_native_call_identity() {
    let mut frame: TelemetryFrame = serde_json::from_value(json!({"agentId":"agent","harness":"claude-code","eventType":"tool_call","timestamp":1000,"data":{"toolName":"Skill","toolCallId":"call-1","toolInput":{"skill":"plugin:review","args":"sensitive arguments"}}})).unwrap();
    let first = usage::extract(&frame);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].name, "plugin:review");
    assert_eq!(first[0].operation, "invoke");
    assert_eq!(first[0].evidence.tool_call_id, "call-1");
    assert!(!format!("{:?}", first[0]).contains("sensitive arguments"));
    frame.timestamp = 2000;
    frame.seq = 500;
    assert_eq!(usage::extract(&frame)[0].id, first[0].id);
    frame.subagent_id = Some("child".into());
    assert_ne!(usage::extract(&frame)[0].id, first[0].id);
    frame.data.tool_call_id = None;
    let fallback = usage::extract(&frame)[0].id.clone();
    frame.seq += 1;
    assert_eq!(usage::extract(&frame)[0].id, fallback);
    frame.timestamp += 1;
    assert_ne!(usage::extract(&frame)[0].id, fallback);
    frame.timestamp = 0;
    assert!(usage::extract(&frame).is_empty());
}

#[test]
fn context_resolution_prefers_specific_models_and_reports_real_capacity() {
    for (name, expected) in [
        ("openai/GPT-5", 400_000),
        ("gpt-5.4", 1_050_000),
        ("gpt-5.5", 1_050_000),
        ("google/gemini-2.5-pro", 1_048_576),
        ("anthropic/claude-opus-5", 1_000_000),
        ("claude-sonnet-4-5", 200_000),
        ("gpt-4-32k", 32_768),
        ("o1-preview", 128_000),
        ("o1", 200_000),
        ("", 128_000),
    ] {
        assert_eq!(models::resolve_context_window(name), expected, "{name}");
    }
    assert_eq!(models::calculate_context_fullness(50_000, 200_000), 0.25);
    assert_eq!(models::calculate_context_fullness(50_000, 0), 0.0);
    for (model, expected) in [
        ("gpt-4-32k-custom", 32768),
        ("o1-preview-custom", 128000),
        ("gemini-1.5-pro-suffix", 2000000),
        ("claude-next", 200000),
        ("gemini-next", 1000000),
        ("gpt-3.5-next", 16385),
        ("gpt-4-next", 8192),
        ("gpt-4o-next", 128000),
        ("gpt-4-turbo-next", 128000),
        ("o1-new", 200000),
        ("o3-new", 200000),
        ("unknown", 128000),
        ("claude-sonnet-4-5:1m", 1000000),
    ] {
        assert_eq!(models::resolve_context_window(model), expected, "{model}");
    }
}

#[test]
fn telemetry_and_server_events_preserve_nested_data_and_optional_fields() {
    let activity = json!({"lifecycle":"EXITED","activity":"WAITING_QUESTION","title":"Review","action":"testing","summary":"Completed","summaryUpdatedAt":12,"actionStale":false,"phase":"testing","activeTool":"shell","activeTarget":"src","activeToolStartedAt":10,"question":"Proceed?","lastThinkingExcerpt":"checking","lastError":"failure","rateLimitResetAt":20,"retryAfterSeconds":3,"model":"model","contextWindow":200000,"contextFullness":0.25,"cost":{"currency":"USD","total":1.25,"isEstimated":true},"subagentCount":1,"activeSubagents":[{"id":"child","activity":"BUSY","activeTool":"read","action":"investigating","lastError":"last","status":"settling","startedAt":9,"completedAt":11}],"currentRun":{"id":"run","pid":123,"harnessVersion":"1","startedAt":1,"endedAt":12},"firstStartedAt":1,"updatedAt":12,"hasUnseenCompletion":true,"completedAt":12});
    let agent:AgentState=serde_json::from_value(json!({"id":"a","sessionId":"session","harness":"codex","activity":activity,"isHidden":true,"hiddenAt":13,"workspace":{"isWorktree":true,"branch":"main","isDetached":false,"relPath":null,"cwd":"/project"}})).unwrap();
    assert_eq!(agent.activity.lifecycle, LifecycleState::Exited);
    assert_eq!(
        agent.activity.active_subagents[0].status,
        SubagentStatus::Settling
    );
    assert_eq!(
        serde_json::from_value::<AgentState>(serde_json::to_value(&agent).unwrap()).unwrap(),
        agent
    );
    let frame:TelemetryFrame=serde_json::from_value(json!({"version":"1","seq":4,"envId":"env","agentId":"a","sessionId":"session","subagentId":"child","pid":123,"harness":"codex","harnessVersion":"1","timestamp":12,"eventType":"agent_exit","data":{"toolCallId":"call"}})).unwrap();
    let server = ServerEvent {
        kind: "snapshot".into(),
        at: 13,
        agent: Some(agent.clone()),
        agents: vec![agent.clone()],
        agent_id: "a".into(),
        environment: Some(EnvironmentInfo::default()),
        environments: vec![EnvironmentInfo::default()],
        event: Some(frame.clone()),
    };
    assert_eq!(
        serde_json::from_value::<ServerEvent>(serde_json::to_value(&server).unwrap()).unwrap(),
        server
    );
    let observer = ObserverMessage {
        kind: "frames".into(),
        env_id: "env".into(),
        environment: Some(EnvironmentInfo::default()),
        since: 2,
        dropped: 1,
        frames: vec![frame],
        ..Default::default()
    };
    assert_eq!(
        serde_json::from_value::<ObserverMessage>(serde_json::to_value(&observer).unwrap())
            .unwrap(),
        observer
    );
    let response:StatusResponse=serde_json::from_value(json!({"status":"ok","environments":[{"id":"env"}],"activeAgentCount":2,"requiresAttentionCount":1,"totalFleetSpend":1.25})).unwrap();
    assert_eq!(response.environments[0].id, "env");
    let group = ProjectGroup {
        agents: vec![agent],
        total_cost: 1.25,
        active_agent_count: 1,
        ..Default::default()
    };
    assert_eq!(
        serde_json::from_value::<ProjectGroup>(serde_json::to_value(&group).unwrap()).unwrap(),
        group
    );
    let ingester: IngesterMessage = serde_json::from_value(json!({"type":"ack","upTo":4})).unwrap();
    assert_eq!(
        serde_json::to_value(ingester).unwrap(),
        json!({"type":"ack","upTo":4})
    );
    for phase in [
        "planning",
        "editing",
        "testing",
        "debugging",
        "investigating",
        "future",
    ] {
        let parsed: AgentPhase = serde_json::from_value(json!(phase)).unwrap();
        assert_eq!(parsed.as_str(), phase);
        assert_eq!(serde_json::to_value(parsed).unwrap(), json!(phase));
    }
    for status in ["running", "completed", "settling", ""] {
        let parsed: SubagentStatus = serde_json::from_value(json!(status)).unwrap();
        assert_eq!(parsed.as_str(), status);
    }
    let empty: AgentActivity = serde_json::from_value(json!({"activeSubagents":null})).unwrap();
    assert!(empty.active_subagents.is_empty());
}

#[test]
fn ingest_tokens_use_camel_case_and_explicit_nulls() {
    let token = IngestToken {
        id: "3f9c0a1b2c3d4e5f".into(),
        label: "devbox".into(),
        created_at: 1_765_400_000_000,
        last_used_at: None,
        revoked_at: Some(1_765_400_000_500),
    };
    let wire = serde_json::to_value(&token).unwrap();
    assert_eq!(
        wire,
        json!({"id":"3f9c0a1b2c3d4e5f","label":"devbox","createdAt":1_765_400_000_000_i64,"lastUsedAt":null,"revokedAt":1_765_400_000_500_i64})
    );
    assert_eq!(serde_json::from_value::<IngestToken>(wire).unwrap(), token);
}

#[test]
fn retention_modes_round_trip_and_unknown_names_are_rejected() {
    use agent_common::types::Retention;
    for mode in [Retention::Observation, Retention::Archival] {
        assert_eq!(mode.as_str().parse(), Ok(mode));
    }
    assert_eq!(Retention::default(), Retention::Observation);
    assert!(
        "Archival"
            .parse::<Retention>()
            .unwrap_err()
            .contains("Archival")
    );
}

#[test]
fn every_harness_the_parser_reads_has_a_named_type() {
    use agent_common::types::HarnessType;
    for harness in agent_parser::Harness::ALL {
        let name = harness.as_str();
        let parsed: HarnessType = serde_json::from_value(json!(name)).unwrap();
        assert!(!matches!(parsed, HarnessType::Unknown(_)), "{name}");
        assert_eq!(parsed.as_str(), name);
    }
}

#[test]
fn only_session_ids_that_cannot_repeat_are_global() {
    use agent_common::types::{HarnessType, is_global_session_id};
    let global = |harness: &HarnessType, id: &str| is_global_session_id(harness, id);
    let uuid = "0199c0de-1111-7222-8333-444455556666";
    assert!(global(&HarnessType::Codex, uuid));
    assert!(global(&HarnessType::T3Code, &format!("thread:{uuid}")));
    assert!(global(
        &HarnessType::Opencode,
        "ses_12fad7a2bffeLm3nOpQrStUvWx"
    ));
    for id in ["", "42", "session", "ses_1", "deadbeef", "fix-login-page"] {
        assert!(!global(&HarnessType::Opencode, id), "{id}");
    }
    assert!(!global(&HarnessType::Pi, "ses_12fad7a2bffeLm3nOpQrStUvWx"));
}
