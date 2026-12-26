use agent_common::types::*;
use agent_status_store::{
    compact::{CompactOptions, compact_database},
    open_reader, open_writer,
    payload::{EncodedPayload, decode_row, encode_json},
    read, schema, write,
};
use rusqlite::{Connection, params};
use serde_json::json;

fn agent_fixture(id: &str) -> AgentState {
    AgentState {
        id: id.into(),
        session_id: format!("session-{id}"),
        harness: HarnessType::Codex,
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
            usage: TokenUsage {
                input: 100,
                output: 50,
                total: 150,
                ..Default::default()
            },
            cost: Some(CostInfo {
                currency: "USD".into(),
                total: 0.25,
                is_estimated: false,
            }),
            current_run: Some(RunInfo {
                id: format!("run-{id}"),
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
fn compresses_medium_and_deduplicates_large_payloads_with_refcount_gc() {
    let mut db = open_writer(":memory:").unwrap();
    let agent = agent_fixture("a1");
    let tx = db.transaction().unwrap();
    write::save_agent(&tx, &agent).unwrap();

    // Small payload stays plain JSON.
    let small = TelemetryFrame {
        agent_id: agent.id.clone(),
        harness: agent.harness.clone(),
        event_type: "thinking".into(),
        timestamp: 1000,
        data: EventData {
            content: Some("short".into()),
            ..Default::default()
        },
        ..Default::default()
    };
    let small_id = write::record_event(&tx, &small, &Default::default()).unwrap();

    // Medium payload (between 128B and 1024B) uses inline zstd blob.
    let medium_text = "repeated medium payload text ".repeat(15);
    let medium = TelemetryFrame {
        agent_id: agent.id.clone(),
        harness: agent.harness.clone(),
        event_type: "agent_message".into(),
        timestamp: 2000,
        data: EventData {
            content: Some(medium_text.clone()),
            ..Default::default()
        },
        ..Default::default()
    };
    let medium_id = write::record_event(&tx, &medium, &Default::default()).unwrap();

    // Large payload (>= 1024B) is stored once in telemetry_blobs and deduplicated across rows.
    let large_text = "identical large tool output block\n".repeat(120);
    let large_a = TelemetryFrame {
        agent_id: agent.id.clone(),
        harness: agent.harness.clone(),
        event_type: "tool_result".into(),
        timestamp: 3000,
        data: EventData {
            tool_output: Some(large_text.clone()),
            ..Default::default()
        },
        source: Some(EventSource {
            id: "src-a".into(),
            revision: Some("r1".into()),
            updated_at: Some(3000),
        }),
        ..Default::default()
    };
    let large_b = TelemetryFrame {
        agent_id: agent.id.clone(),
        harness: agent.harness.clone(),
        event_type: "tool_result".into(),
        timestamp: 4000,
        data: EventData {
            tool_output: Some(large_text.clone()),
            ..Default::default()
        },
        source: Some(EventSource {
            id: "src-b".into(),
            revision: Some("r1".into()),
            updated_at: Some(4000),
        }),
        ..Default::default()
    };
    let large_a_id = write::record_event(&tx, &large_a, &Default::default()).unwrap();
    let large_b_id = write::record_event(&tx, &large_b, &Default::default()).unwrap();
    tx.commit().unwrap();

    // Verify storage representation in SQLite.
    let row_shape = |id: i64| -> (bool, bool, bool) {
        db.query_row(
            "SELECT data_json != '', data_blob IS NOT NULL, blob_sha256 IS NOT NULL FROM telemetry_events WHERE id=?",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap()
    };
    assert_eq!(row_shape(small_id), (true, false, false));
    assert_eq!(row_shape(medium_id), (false, true, false));
    assert_eq!(row_shape(large_a_id), (false, false, true));
    assert_eq!(row_shape(large_b_id), (false, false, true));

    let (blob_count, ref_count): (i64, i64) = db
        .query_row(
            "SELECT COUNT(*), SUM(ref_count) FROM telemetry_blobs",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!((blob_count, ref_count), (1, 2));

    // Verify transparent readback of all 4 rows.
    let events = read::events(&db, &agent.id, 10, 0, None, 5000).unwrap();
    assert_eq!(events.len(), 4);
    assert_eq!(
        events[0].data.tool_output.as_deref(),
        Some(large_text.as_str())
    );
    assert_eq!(
        events[1].data.tool_output.as_deref(),
        Some(large_text.as_str())
    );
    assert_eq!(
        events[2].data.content.as_deref(),
        Some(medium_text.as_str())
    );
    assert_eq!(events[3].data.content.as_deref(), Some("short"));

    // Updating src-a to a different large payload drops ref_count of old blob to 1 and creates a new blob.
    let mut updated_a = large_a.clone();
    updated_a.data.tool_output = Some("different large tool output block\n".repeat(120));
    updated_a.source = Some(EventSource {
        id: "src-a".into(),
        revision: Some("r2".into()),
        updated_at: Some(3500),
    });
    let tx = db.transaction().unwrap();
    write::record_event(&tx, &updated_a, &Default::default()).unwrap();
    tx.commit().unwrap();
    let blob_count: i64 = db
        .query_row("SELECT COUNT(*) FROM telemetry_blobs", [], |r| r.get(0))
        .unwrap();
    assert_eq!(blob_count, 2);

    // Expiring raw events before 3500 deletes small, medium, and updated_a (ts 3000), freeing updated_a's blob
    // while keeping large_b's blob and keeping the agent session itself intact.
    let tx = db.transaction().unwrap();
    let deleted = write::prune_events(&tx, 3500).unwrap();
    tx.commit().unwrap();
    assert_eq!(deleted, 3);
    let (blob_count, ref_count): (i64, i64) = db
        .query_row(
            "SELECT COUNT(*), COALESCE(SUM(ref_count),0) FROM telemetry_blobs",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!((blob_count, ref_count), (1, 1));
    assert!(read::agent(&db, &agent.id, 5000).is_ok());

    // Deleting the agent via observation prune releases its remaining blob too.
    let tx = db.transaction().unwrap();
    write::prune(&tx, 0, 5000).unwrap();
    tx.commit().unwrap();
    let blob_count: i64 = db
        .query_row("SELECT COUNT(*) FROM telemetry_blobs", [], |r| r.get(0))
        .unwrap();
    assert_eq!(blob_count, 0);
}

#[test]
fn metadata_only_storage_records_sources_and_usage_without_storing_event_row() {
    let mut db = open_writer(":memory:").unwrap();
    let mut agent = agent_fixture("a1");
    agent.harness = HarnessType::ClaudeCode;
    let tx = db.transaction().unwrap();
    write::save_agent(&tx, &agent).unwrap();
    let frame = TelemetryFrame {
        agent_id: agent.id.clone(),
        harness: agent.harness.clone(),
        event_type: "tool_call".into(),
        timestamp: 1000,
        data: EventData {
            tool_name: Some("Skill".into()),
            tool_call_id: Some("c1".into()),
            tool_input: Some(serde_json::Map::from_iter([(
                "skill".into(),
                "review".into(),
            )])),
            ..Default::default()
        },
        source: Some(EventSource {
            id: "old-src".into(),
            revision: Some("r1".into()),
            updated_at: Some(1000),
        }),
        ..Default::default()
    };
    let id = write::record_event_with_storage(&tx, &frame, &Default::default(), false).unwrap();
    tx.commit().unwrap();

    assert_eq!(id, 0);
    assert!(
        read::events(&db, &agent.id, 10, 0, None, 2000)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        read::event_source(&db, &frame).unwrap().unwrap().event_id,
        0
    );
    assert_eq!(
        read::usage(&db, &agent.id, 2000).unwrap().skills[0].name,
        "review"
    );
}

#[test]
fn corrupt_compressed_payload_returns_compression_error() {
    assert!(matches!(
        decode_row("", Some(b"not valid zstd"), None),
        Err(agent_status_store::Error::Compression(_))
    ));
    let encoded = encode_json(&"x".repeat(200)).unwrap();
    assert!(matches!(encoded, EncodedPayload::InlineBlob(_)));
    if let EncodedPayload::InlineBlob(bytes) = encoded {
        assert_eq!(decode_row("", Some(&bytes), None).unwrap(), "x".repeat(200));
    }
}

#[test]
fn compact_database_scrubs_images_deduplicates_expires_old_events_and_shrinks_v19_db() {
    let dir = tempfile::tempdir().unwrap();
    let src_path = dir.path().join("legacy-v19.db");
    let dst_path = dir.path().join("compacted.db");

    // Build a realistic v19 database with inline base64 images, duplicate payloads, and old events.
    let mut src = open_writer(&src_path).unwrap();
    let agent = agent_fixture("a1");
    let tx = src.transaction().unwrap();
    write::save_agent(&tx, &agent).unwrap();
    write::save_retention(&tx, Retention::Archival).unwrap();
    tx.commit().unwrap();

    // Downgrade schema marker and remove v20 additions to test compacting a real v19 live DB.
    src.execute_batch(
        "DROP TABLE telemetry_blobs;
         ALTER TABLE telemetry_events DROP COLUMN data_blob;
         ALTER TABLE telemetry_events DROP COLUMN blob_sha256;
         PRAGMA user_version=19;",
    )
    .unwrap();

    // "q6ur" is valid standard base64 for 3 bytes (0xAB, 0xAB, 0xAB); 21_845 copies = 65_535 bytes.
    let fake_png = "q6ur".repeat(21_845);
    let big_duplicate = "duplicated log output line for compression and dedup test\n".repeat(200);
    let image_event = json!({
        "role": "toolResult",
        "toolOutput": json!([
            {"type": "input_text", "text": "captured screenshot"},
            {"type": "input_image", "image_url": format!("data:image/png;base64,{fake_png}")}
        ]).to_string(),
        "images": [{"mediaType": "image/png", "data": fake_png}]
    })
    .to_string();
    let dup_event = json!({
        "role": "toolResult",
        "toolOutput": big_duplicate
    })
    .to_string();
    let oversized_event = json!({
        "role": "toolResult",
        "toolOutput": "Z".repeat(4096)
    })
    .to_string();

    let tx = src.transaction().unwrap();
    // Event 1: old (expired by 10_000 ms cutoff)
    tx.execute(
        "INSERT INTO telemetry_events(agent_id,event_type,timestamp,data_json) VALUES(?1,'tool_result',1000,?2)",
        params![agent.id, image_event],
    )
    .unwrap();
    // Events 2..=5: recent image events
    for ts in [20_000i64, 21_000, 22_000, 23_000] {
        tx.execute(
            "INSERT INTO telemetry_events(agent_id,event_type,timestamp,data_json) VALUES(?1,'tool_result',?2,?3)",
            params![agent.id, ts, image_event],
        )
        .unwrap();
    }
    // Events 6..=7: identical large text payloads (should deduplicate to 1 blob)
    for ts in [24_000i64, 25_000] {
        tx.execute(
            "INSERT INTO telemetry_events(agent_id,event_type,timestamp,data_json) VALUES(?1,'tool_result',?2,?3)",
            params![agent.id, ts, dup_event],
        )
        .unwrap();
    }
    // Event 8: oversized text payload
    tx.execute(
        "INSERT INTO telemetry_events(agent_id,event_type,timestamp,data_json) VALUES(?1,'tool_result',26000,?2)",
        params![agent.id, oversized_event],
    )
    .unwrap();
    tx.commit().unwrap();
    src.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
        .unwrap();
    drop(src);

    let mut progress_calls = 0usize;
    let report = compact_database(
        &src_path,
        &dst_path,
        &CompactOptions {
            max_event_age_ms: Some(10_000),
            now_ms: 26_000,
            max_text_field_bytes: 2048,
            batch_size: 3,
        },
        |_| progress_calls += 1,
    )
    .unwrap();

    assert!(progress_calls >= 2);
    assert_eq!(report.events_read, 8);
    assert_eq!(report.events_expired, 1);
    assert_eq!(report.events_kept, 7);
    assert_eq!(report.sanitize.images_stripped, 8); // 4 kept image events * (1 in images + 1 in toolOutput)
    assert!(report.sanitize.fields_truncated >= 1);
    assert!(report.blobs_deduplicated >= 1);
    assert!(
        report.output_bytes < report.source_bytes / 5,
        "expected drastic shrinkage: source={} output={}",
        report.source_bytes,
        report.output_bytes
    );

    // Existing output path is refused to avoid clobbering a live file.
    assert!(compact_database(&src_path, &dst_path, &CompactOptions::default(), |_| {}).is_err());

    // Verify compacted DB is valid schema v20, preserves session/totals/retention, and reads cleanly.
    let reader = open_reader(&dst_path).unwrap();
    let version: i64 = reader
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, schema::VERSION);
    assert_eq!(read::retention(&reader).unwrap(), Some(Retention::Archival));
    let stored_agent = read::agent(&reader, &agent.id, 26_000).unwrap();
    assert_eq!(stored_agent.activity.usage.total, 150);
    assert_eq!(stored_agent.activity.cost.unwrap().total, 0.25);

    let events = read::events(&reader, &agent.id, 20, 0, None, 26_000).unwrap();
    assert_eq!(events.len(), 7);
    // Newest event (id 8) was truncated at 2048 bytes.
    assert!(events[0].data.tool_output.as_ref().unwrap().len() <= 2048);
    assert!(
        events[0]
            .data
            .tool_output
            .as_ref()
            .unwrap()
            .contains("[truncated:")
    );
    // Image events (ids 2..=5) have empty image data and recorded strippedImages metadata.
    assert!(events[6].data.images[0].data.is_empty());
    assert_eq!(events[6].data.images[0].media_type, "image/png");
    assert_eq!(
        events[6].data.native.as_ref().unwrap()["strippedImages"][0]["byteSize"],
        21_845 * 3
    );

    // Compaction also works on an already-v20 database.
    let dst2_path = dir.path().join("recompacted.db");
    let second =
        compact_database(&dst_path, &dst2_path, &CompactOptions::default(), |_| {}).unwrap();
    assert_eq!(second.events_kept, 7);
    assert_eq!(second.sanitize.images_stripped, 0);
}

#[test]
fn migration_from_v19_to_v20_preserves_existing_uncompressed_rows() {
    let mut db = Connection::open_in_memory().unwrap();
    db.pragma_update(None, "foreign_keys", true).unwrap();
    schema::migrate(&mut db).unwrap();
    db.execute_batch(
        "DROP TABLE telemetry_blobs;
         ALTER TABLE telemetry_events DROP COLUMN data_blob;
         ALTER TABLE telemetry_events DROP COLUMN blob_sha256;
         PRAGMA user_version=19;",
    )
    .unwrap();
    let agent = agent_fixture("legacy");
    let tx = db.transaction().unwrap();
    write::save_agent(&tx, &agent).unwrap();
    tx.execute(
        "INSERT INTO telemetry_events(agent_id,event_type,timestamp,data_json) VALUES(?1,'agent_message',1000,'{\"content\":\"hello from v19\"}')",
        [&agent.id],
    )
    .unwrap();
    tx.commit().unwrap();

    schema::migrate(&mut db).unwrap();
    let events = read::events(&db, &agent.id, 10, 0, None, 2000).unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].data.content.as_deref(), Some("hello from v19"));
}
