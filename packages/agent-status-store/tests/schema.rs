use agent_status_store::{read::focus_token, schema::migrate, write::bind_focus_token};
use rusqlite::Connection;

#[test]
fn migration_preserves_historical_rows_and_foreign_keys() {
    let mut db = Connection::open_in_memory().unwrap();
    db.pragma_update(None, "foreign_keys", true).unwrap();
    db.execute_batch(include_str!("../src/sql/v1.sql")).unwrap();
    db.execute_batch("INSERT INTO environments VALUES('env','Local','host','linux','user',0,1000);
        INSERT INTO agents(id,session_id,environment_id,harness,project_id,project_name,canonical_root,branch,cwd,first_started_at,updated_at,activity)
        VALUES('agent','session','env','claude-code','project','project','/repo','main','/repo',1000,1000,'BUSY');
        INSERT INTO telemetry_events(agent_id,event_type,timestamp,data_json) VALUES('agent','tool_call',1000,'{\"toolName\":\"Skill\",\"toolCallId\":\"call\",\"toolInput\":{\"skill\":\"review\"}}');
        PRAGMA user_version=1;").unwrap();
    migrate(&mut db).unwrap();
    migrate(&mut db).unwrap();
    assert_eq!(
        db.query_row("SELECT activity FROM agents", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "BUSY"
    );
    assert_eq!(
        db.query_row("SELECT COUNT(*) FROM telemetry_events", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert_eq!(
        db.query_row("SELECT name FROM usage_observations", [], |r| r
            .get::<_, String>(0))
            .unwrap(),
        "review"
    );
    db.execute("UPDATE agents SET activity='RATE_LIMITED'", [])
        .unwrap();
    assert!(db.execute("INSERT INTO telemetry_events(agent_id,event_type,timestamp,data_json) VALUES('missing','event',1,'{}')", []).is_err());
}

fn table_exists(db: &Connection, name: &str) -> bool {
    db.query_row(
        "SELECT COUNT(*) FROM sqlite_schema WHERE type='table' AND name=?",
        [name],
        |r| r.get::<_, i64>(0),
    )
    .unwrap()
        == 1
}

#[test]
fn version_twelve_adds_ingest_tokens_to_fresh_and_version_eleven_databases() {
    let mut fresh = Connection::open_in_memory().unwrap();
    migrate(&mut fresh).unwrap();
    assert!(table_exists(&fresh, "ingest_tokens"));
    assert_eq!(
        fresh
            .query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        agent_status_store::schema::VERSION
    );

    // A version-eleven database is the current schema without the token table.
    let mut db = Connection::open_in_memory().unwrap();
    migrate(&mut db).unwrap();
    db.execute_batch("DROP TABLE agent_focus_tokens; DROP TABLE ingest_tokens; PRAGMA user_version=11;
        INSERT INTO environments VALUES('env','Local','host','linux','user',0,1000);
        INSERT INTO agents(id,session_id,environment_id,harness,project_id,project_name,canonical_root,branch,cwd,first_started_at,updated_at,activity)
        VALUES('agent','session','env','agy','project','project','/repo','main','/repo',1000,1000,'IDLE');").unwrap();
    migrate(&mut db).unwrap();
    assert!(table_exists(&db, "ingest_tokens"));
    assert_eq!(
        db.query_row("SELECT harness FROM agents", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "agy"
    );
    db.execute(
        "INSERT INTO ingest_tokens(id,label,token_hash,created_at) VALUES('a','one',x'00',1)",
        [],
    )
    .unwrap();
    assert!(
        db.execute(
            "INSERT INTO ingest_tokens(id,label,token_hash,created_at) VALUES('b','two',x'00',2)",
            []
        )
        .is_err()
    );
    assert!(
        db.execute(
            "INSERT INTO ingest_tokens(id,label,token_hash) VALUES('c','three',x'01')",
            []
        )
        .is_err()
    );
}

#[test]
fn failed_migration_rolls_back_data_and_version() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE VIEW agents AS SELECT 1 AS id")
        .unwrap();
    assert!(migrate(&mut db).is_err());
    assert_eq!(
        db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert!(db.prepare("SELECT * FROM environments").is_err());
}

fn version_five(db: &Connection) {
    db.execute_batch(include_str!("../src/sql/v1.sql")).unwrap();
    db.execute_batch(
        "ALTER TABLE agents ADD COLUMN is_hidden INTEGER NOT NULL DEFAULT 0;
        ALTER TABLE agents ADD COLUMN hidden_at INTEGER;
        ALTER TABLE agents ADD COLUMN active_tool_started_at INTEGER;
        ALTER TABLE agents ADD COLUMN active_subagents TEXT;
        ALTER TABLE agents ADD COLUMN model TEXT;
        ALTER TABLE agents ADD COLUMN context_window INTEGER;
        ALTER TABLE agents ADD COLUMN context_fullness REAL;
        PRAGMA user_version=5;",
    )
    .unwrap();
}

fn version_ten(db: &Connection) {
    version_five(db);
    db.execute_batch(include_str!("../src/sql/v6.sql")).unwrap();
    db.execute_batch(
        "ALTER TABLE agents ADD COLUMN rate_limit_reset_at INTEGER;
        ALTER TABLE agents ADD COLUMN retry_after_seconds INTEGER;
        ALTER TABLE agents ADD COLUMN has_unseen_completion INTEGER NOT NULL DEFAULT 0;
        ALTER TABLE agents ADD COLUMN completed_at INTEGER;
        ALTER TABLE agents ADD COLUMN summary TEXT;
        ALTER TABLE agents ADD COLUMN summary_updated_at INTEGER;
        PRAGMA user_version=10;",
    )
    .unwrap();
    db.execute_batch(include_str!("../src/sql/usage.sql"))
        .unwrap();
}

#[test]
fn antigravity_migration_preserves_agents_and_dependent_objects() {
    let mut db = Connection::open_in_memory().unwrap();
    version_ten(&db);
    db.pragma_update(None, "foreign_keys", true).unwrap();
    db.execute_batch(
        "INSERT INTO environments VALUES('env','Local','host','linux','user',0,1000);
        INSERT INTO agents(id,session_id,environment_id,harness,project_id,project_name,canonical_root,branch,cwd,first_started_at,updated_at,activity,summary)
        VALUES('agent','session','env','codex','project','project','/repo','main','/repo',1000,1000,'IDLE','Retained summary');
        INSERT INTO telemetry_events(agent_id,event_type,timestamp,data_json) VALUES('agent','session_start',1000,'{}');
        CREATE INDEX custom_agent_summary ON agents(summary);
        CREATE TRIGGER custom_agent_update AFTER UPDATE ON agents BEGIN
            UPDATE telemetry_events SET timestamp = NEW.updated_at WHERE agent_id = NEW.id;
        END;",
    ).unwrap();

    migrate(&mut db).unwrap();
    db.execute("UPDATE agents SET harness='agy', updated_at=2000", [])
        .unwrap();
    assert!(db.execute("UPDATE agents SET harness=''", []).is_err());
    db.execute("UPDATE agents SET harness='future-harness'", [])
        .unwrap();
    assert_eq!(
        db.query_row(
            "SELECT summary FROM agents INDEXED BY custom_agent_summary",
            [],
            |row| row.get::<_, String>(0)
        )
        .unwrap(),
        "Retained summary",
    );
    assert_eq!(
        db.query_row("SELECT timestamp FROM telemetry_events", [], |row| row
            .get::<_, i64>(0))
            .unwrap(),
        2000,
    );
    assert!(
        db.pragma_query_value(None, "foreign_keys", |row| row.get::<_, bool>(0))
            .unwrap()
    );
}

#[test]
fn rebuild_failure_restores_foreign_keys_and_preserves_original_schema() {
    let mut db = Connection::open_in_memory().unwrap();
    version_five(&db);
    db.pragma_update(None, "foreign_keys", false).unwrap();
    db.execute("INSERT INTO telemetry_events(agent_id,event_type,timestamp,data_json) VALUES('orphan','event',1000,'{}')",[]).unwrap();
    assert!(matches!(
        migrate(&mut db),
        Err(agent_status_store::Error::ForeignKey { .. })
    ));
    assert_eq!(
        db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        5
    );
    assert!(
        db.query_row("PRAGMA foreign_keys", [], |r| r.get::<_, bool>(0))
            .unwrap()
    );
    assert_eq!(
        db.query_row("SELECT COUNT(*) FROM telemetry_events", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert!(db.prepare("SELECT * FROM agents_new").is_err());
}

#[test]
fn partially_added_rate_limit_and_completion_columns_are_recovered() {
    for (version, columns) in [
        (
            6,
            "ALTER TABLE agents ADD COLUMN rate_limit_reset_at INTEGER;",
        ),
        (
            6,
            "ALTER TABLE agents ADD COLUMN rate_limit_reset_at INTEGER; ALTER TABLE agents ADD COLUMN retry_after_seconds INTEGER;",
        ),
        (
            7,
            "ALTER TABLE agents ADD COLUMN has_unseen_completion INTEGER NOT NULL DEFAULT 0;",
        ),
        (
            7,
            "ALTER TABLE agents ADD COLUMN has_unseen_completion INTEGER NOT NULL DEFAULT 0; ALTER TABLE agents ADD COLUMN completed_at INTEGER;",
        ),
    ] {
        let mut db = Connection::open_in_memory().unwrap();
        version_five(&db);
        db.execute_batch(include_str!("../src/sql/v6.sql")).unwrap();
        if version == 7 {
            db.execute_batch("ALTER TABLE agents ADD COLUMN rate_limit_reset_at INTEGER; ALTER TABLE agents ADD COLUMN retry_after_seconds INTEGER;").unwrap();
        }
        db.pragma_update(None, "user_version", version).unwrap();
        db.execute_batch(columns).unwrap();
        migrate(&mut db).unwrap();
        db.execute_batch("INSERT INTO environments VALUES('env','label','host','linux','user',0,1000);
            INSERT INTO agents(id,session_id,environment_id,harness,project_id,project_name,canonical_root,branch,cwd,first_started_at,updated_at,activity,rate_limit_reset_at,retry_after_seconds,has_unseen_completion,completed_at)
            VALUES('agent','session','env','pi','project','project','/repo','main','/repo',1000,1000,'RATE_LIMITED',1100,10,1,1000);").unwrap();
        assert_eq!(
            db.query_row("SELECT retry_after_seconds FROM agents", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            10
        );
    }
}

#[test]
fn invalid_historical_usage_rolls_back_and_newer_schema_is_rejected() {
    let mut db = Connection::open_in_memory().unwrap();
    version_ten(&db);
    db.execute_batch("DROP TABLE usage_observations; PRAGMA user_version=9;
        INSERT INTO environments VALUES('env','label','host','linux','user',0,1000);
        INSERT INTO agents(id,session_id,environment_id,harness,project_id,project_name,canonical_root,branch,cwd,first_started_at,updated_at,activity)
        VALUES('agent','session','env','pi','project','project','/repo','main','/repo',1000,1000,'IDLE');
        INSERT INTO telemetry_events(agent_id,event_type,timestamp,data_json) VALUES('agent','tool_call',1000,'invalid JSON');").unwrap();
    assert!(matches!(
        migrate(&mut db),
        Err(agent_status_store::Error::Json(_))
    ));
    assert_eq!(
        db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        9
    );
    assert!(db.prepare("SELECT * FROM usage_observations").is_err());
    let future = agent_status_store::schema::VERSION + 1;
    db.pragma_update(None, "user_version", future).unwrap();
    assert!(matches!(
        migrate(&mut db),
        Err(agent_status_store::Error::SchemaVersion(v)) if v == future
    ));
}

#[test]
fn focus_binding_migration_preserves_existing_and_new_telemetry_on_rollback() {
    let mut db = Connection::open_in_memory().unwrap();
    db.pragma_update(None, "foreign_keys", true).unwrap();
    migrate(&mut db).unwrap();
    db.execute_batch("DROP TABLE IF EXISTS agent_focus_tokens; PRAGMA user_version=12;
        INSERT INTO environments VALUES('env','Local','host','linux','user',0,1000);
        INSERT INTO agents(id,session_id,environment_id,harness,project_id,project_name,canonical_root,branch,cwd,first_started_at,updated_at,activity)
        VALUES('agent','session','env','codex','project','project','/repo','main','/repo',1000,1000,'IDLE');
        INSERT INTO ingest_tokens(id,label,token_hash,created_at) VALUES('a','one',x'00',1),('b','two',x'01',2);
        INSERT INTO telemetry_events(agent_id,event_type,timestamp,data_json) VALUES('agent','event',1,'{}');")
        .unwrap();
    migrate(&mut db).unwrap();
    assert!(table_exists(&db, "agent_focus_tokens"));
    assert_eq!(
        db.query_row("SELECT COUNT(*) FROM agent_focus_tokens", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
    {
        let tx = db.transaction().unwrap();
        assert!(focus_token(&tx, "agent").unwrap().is_none());
        assert!(!bind_focus_token(&tx, "agent", "missing").unwrap());
        assert!(bind_focus_token(&tx, "agent", "a").unwrap());
        assert!(bind_focus_token(&tx, "agent", "a").unwrap());
        assert!(!bind_focus_token(&tx, "agent", "b").unwrap());
        assert_eq!(focus_token(&tx, "agent").unwrap().as_deref(), Some("a"));
        tx.execute("UPDATE ingest_tokens SET revoked_at=3 WHERE id='a'", [])
            .unwrap();
        assert!(focus_token(&tx, "agent").unwrap().is_none());
        assert!(!bind_focus_token(&tx, "agent", "a").unwrap());
        assert!(bind_focus_token(&tx, "agent", "b").unwrap());
        tx.commit().unwrap();
    }
    assert_eq!(focus_token(&db, "agent").unwrap().as_deref(), Some("b"));
    db.execute_batch("INSERT INTO telemetry_events(agent_id,event_type,timestamp,data_json) VALUES('agent','event',2,'{}');
        BEGIN IMMEDIATE; DROP TABLE agent_focus_tokens; PRAGMA user_version=12; COMMIT;").unwrap();
    assert_eq!(
        db.query_row("SELECT COUNT(*) FROM telemetry_events", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        2
    );
    assert!(
        db.prepare("PRAGMA foreign_key_check")
            .unwrap()
            .query([])
            .unwrap()
            .next()
            .unwrap()
            .is_none()
    );
    migrate(&mut db).unwrap();
    assert!(table_exists(&db, "agent_focus_tokens"));
}

#[test]
fn version_fourteen_adds_event_sources_and_keeps_earlier_events() {
    let mut db = Connection::open_in_memory().unwrap();
    migrate(&mut db).unwrap();
    db.execute_batch("DROP TABLE event_sources; DROP TABLE superseded_revisions; PRAGMA user_version=13;
        INSERT INTO environments VALUES('env','Local','host','linux','user',0,1000);
        INSERT INTO agents(id,session_id,environment_id,harness,project_id,project_name,canonical_root,branch,cwd,first_started_at,updated_at,activity)
        VALUES('agent','session','env','pi','project','project','/repo','main','/repo',1000,1000,'IDLE');
        INSERT INTO telemetry_events(agent_id,event_type,timestamp,data_json) VALUES('agent','thinking',1000,'{}');").unwrap();
    migrate(&mut db).unwrap();
    assert!(table_exists(&db, "event_sources") && table_exists(&db, "superseded_revisions"));
    let count = |table: &str| -> i64 {
        db.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap()
    };
    assert_eq!((count("telemetry_events"), count("event_sources")), (1, 0));
    // Without a matching index, each log page would sort the agent's whole history.
    let plan: Vec<String> = db
        .prepare("EXPLAIN QUERY PLAN SELECT data_json FROM telemetry_events WHERE agent_id='agent' ORDER BY id DESC LIMIT 100")
        .unwrap()
        .query_map([], |row| row.get(3))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert!(
        !plan.iter().any(|step| step.contains("TEMP B-TREE")),
        "{plan:?}"
    );
}

#[test]
fn version_sixteen_keeps_every_table_that_refers_to_agents() {
    let mut db = Connection::open_in_memory().unwrap();
    version_ten(&db);
    db.execute_batch("INSERT INTO environments VALUES('env','Local','host','linux','user',0,1000);
        INSERT INTO agents(id,session_id,environment_id,harness,project_id,project_name,canonical_root,branch,cwd,first_started_at,updated_at,activity)
        VALUES('agent','session','env','agy','project','project','/repo','main','/repo',1000,1000,'IDLE');").unwrap_err();
    db.execute_batch("INSERT INTO agents(id,session_id,environment_id,harness,project_id,project_name,canonical_root,branch,cwd,first_started_at,updated_at,activity)
        VALUES('agent','session','env','codex','project','project','/repo','main','/repo',1000,1000,'IDLE');
        INSERT INTO telemetry_events(agent_id,event_type,timestamp,data_json) VALUES('agent','thinking',1000,'{}');").unwrap();
    migrate(&mut db).unwrap();
    let count = |table: &str| -> i64 {
        db.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap()
    };
    assert_eq!((count("agents"), count("telemetry_events")), (1, 1));
    assert!(
        db.prepare("PRAGMA foreign_key_check")
            .unwrap()
            .query([])
            .unwrap()
            .next()
            .unwrap()
            .is_none()
    );
    db.execute("DELETE FROM agents", []).unwrap();
    assert_eq!(count("telemetry_events"), 0);
}

#[test]
fn version_seventeen_removes_child_sessions_from_their_own_subagents() {
    let mut db = Connection::open_in_memory().unwrap();
    migrate(&mut db).unwrap();
    db.execute_batch(
        "INSERT INTO environments VALUES('env','Local','host','linux','user',0,1000);",
    )
    .unwrap();
    for (id, subagents, count) in [
        ("child", r#"[{"id":"child","activity":"BUSY"}]"#, 1),
        ("quiet", "", 1),
        ("parent", r#"[{"id":"inner","activity":"BUSY"}]"#, 1),
    ] {
        db.execute("INSERT INTO agents(id,session_id,environment_id,harness,project_id,project_name,canonical_root,branch,cwd,first_started_at,updated_at,activity,active_subagents,subagent_count)
            VALUES(?1,?1,'env','codex','project','project','/repo','main','/repo',1000,1000,'BUSY',?2,?3)", (id, subagents, count)).unwrap();
    }
    db.execute_batch("INSERT INTO telemetry_events(agent_id,subagent_id,event_type,timestamp,data_json) VALUES('quiet','quiet','thinking',1,'{}'),('parent','inner','thinking',1,'{}'); PRAGMA user_version=16;").unwrap();
    migrate(&mut db).unwrap();
    let count = |id: &str| -> (i64, bool) {
        db.query_row(
            "SELECT subagent_count,active_subagents IS NULL FROM agents WHERE id=?",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
    };
    assert_eq!(count("child"), (0, true));
    assert_eq!(count("quiet"), (0, true));
    assert_eq!(count("parent"), (1, false));
}

#[test]
fn version_nineteen_marks_agents_whose_history_has_no_source() {
    let mut db = Connection::open_in_memory().unwrap();
    db.pragma_update(None, "foreign_keys", true).unwrap();
    migrate(&mut db).unwrap();
    db.execute_batch(
        r#"ALTER TABLE agents DROP COLUMN has_unsourced;
        ALTER TABLE agents DROP COLUMN unsourced_until;
        ALTER TABLE event_sources DROP COLUMN was_live;
        PRAGMA user_version=18;
        INSERT INTO environments VALUES('env','Local','host','linux','user',0,1000);"#,
    )
    .unwrap();
    for (id, total) in [("totals", 10), ("events", 0), ("sourced", 5), ("empty", 0)] {
        db.execute(
            "INSERT INTO agents(id,session_id,environment_id,harness,project_id,project_name,canonical_root,branch,cwd,first_started_at,updated_at,activity,tokens_total)
            VALUES(?1,?1,'env','pi','p','p','/','main','/',1,1,'IDLE',?2)",
            rusqlite::params![id, total],
        )
        .unwrap();
        for (event, stored) in [
            ("run_started", true),
            ("turn_end", id == "events" || id == "sourced"),
        ] {
            if stored {
                db.execute(
                    "INSERT INTO telemetry_events(agent_id,event_type,timestamp,data_json) VALUES(?,?,1,'{}')",
                    [id, event],
                )
                .unwrap();
            }
        }
    }
    db.execute(
        r#"INSERT INTO event_sources(agent_id,subagent_id,source_id,event_id,usage_json) VALUES('sourced','','1',?,'{"total":5}')"#,
        [db.query_row("SELECT id FROM telemetry_events WHERE agent_id='sourced' AND event_type='turn_end'", [], |row| row.get::<_, i64>(0)).unwrap()],
    )
    .unwrap();
    migrate(&mut db).unwrap();
    let marked: Vec<String> = db
        .prepare("SELECT id FROM agents WHERE has_unsourced ORDER BY id")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(marked, ["events", "totals"]);
}
