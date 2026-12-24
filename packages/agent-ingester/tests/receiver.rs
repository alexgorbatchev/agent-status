use agent_common::types::*;
use agent_ingester::{
    classifier::Config,
    herdr,
    ingestion::Ingestion,
    notify::Publisher,
    owner::Owner,
    receiver::{Database, Receiver},
    summarizer::Summarizer,
};
use agent_status_store::read;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    net::{TcpListener, UnixStream},
};
use tokio_tungstenite::{
    connect_async,
    tungstenite::{self, Message, client::IntoClientRequest},
};

type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

struct Fixture {
    _dir: tempfile::TempDir,
    owner: Owner,
    publisher: Arc<Publisher>,
    receiver: Receiver,
    url: String,
    task: tokio::task::JoinHandle<()>,
}
impl Fixture {
    async fn new(config: Config) -> Self {
        Self::with_token(config, "fixture-token").await
    }
    async fn with_token(config: Config, token: &str) -> Self {
        Self::start(
            tempfile::tempdir().unwrap(),
            config,
            token,
            Default::default(),
        )
        .await
    }
    async fn start(
        dir: tempfile::TempDir,
        config: Config,
        token: &str,
        watcher: agent_watcher::Config,
    ) -> Self {
        let owner =
            Owner::start(Ingestion::open(dir.path().join("data.db"), config).unwrap()).unwrap();
        let publisher = Arc::new(
            Publisher::bind(dir.path().join("notify.sock"))
                .await
                .unwrap(),
        );
        let summary = Arc::new(Summarizer::new(Default::default()).await.unwrap());
        let receiver = Receiver::with_local_focus(
            owner.clone(),
            publisher.clone(),
            summary,
            token.into(),
            Database {
                id: "database".parse().unwrap(),
                retention: Retention::Archival,
            },
            watcher,
            Arc::new(herdr::Client::new(dir.path().join("herdr.sock"))),
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let app = receiver.router();
        let cancel = receiver.cancellation_token();
        let task = tokio::spawn(async move {
            axum::serve(listener, app)
                .with_graceful_shutdown(cancel.cancelled_owned())
                .await
                .unwrap();
        });
        Self {
            _dir: dir,
            owner,
            publisher,
            receiver,
            url,
            task,
        }
    }
    async fn socket(&self) -> Socket {
        self.socket_with("fixture-token").await.unwrap()
    }
    async fn socket_with(&self, bearer: &str) -> Result<Socket, tungstenite::Error> {
        let mut request = format!("{}/ws/ingest", self.url.replace("http:", "ws:"))
            .into_client_request()
            .unwrap();
        request
            .headers_mut()
            .insert("Authorization", format!("Bearer {bearer}").parse().unwrap());
        let (socket, response) = connect_async(request).await?;
        assert_eq!(response.headers()[Retention::HEADER], "archival");
        assert_eq!(response.headers()[Retention::DATABASE_HEADER], "database");
        Ok(socket)
    }
    async fn shutdown(self) {
        self.stop().await;
    }
    async fn stop(self) -> tempfile::TempDir {
        self.receiver.shutdown().await;
        self.task.await.unwrap();
        self.publisher.shutdown().await.unwrap();
        self.owner.shutdown().await.unwrap();
        self._dir
    }
}
fn frame(seq: i64, event: &str) -> TelemetryFrame {
    TelemetryFrame {
        version: "1.0".into(),
        seq,
        env_id: "env".into(),
        environment: EnvironmentInfo {
            id: "env".into(),
            platform: "linux".into(),
            ..Default::default()
        },
        agent_id: "agent".into(),
        session_id: "session".into(),
        harness: HarnessType::Pi,
        pid: i64::from(std::process::id()),
        event_type: event.into(),
        timestamp: agent_ingester::receiver::wall_time(),
        ..Default::default()
    }
}
async fn message<S>(socket: &mut tokio_tungstenite::WebSocketStream<S>) -> Value
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let value = tokio::time::timeout(Duration::from_secs(3), socket.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    serde_json::from_str(value.to_text().unwrap()).unwrap()
}

#[tokio::test]
async fn durable_websocket_ack_replay_binding_and_ordered_notifications() {
    let fixture = Fixture::new(Config::default()).await;
    let http = reqwest::Client::new();
    assert_eq!(
        http.get(format!("{}/ws/ingest", fixture.url))
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
    assert_eq!(
        http.get(format!("{}/ws/ingest", fixture.url))
            .bearer_auth("fixture-token")
            .send()
            .await
            .unwrap()
            .status(),
        400
    );
    assert_eq!(
        http.get(format!("{}/healthz", fixture.url))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap(),
        "ok\n"
    );
    assert_eq!(
        http.post(format!("{}/healthz", fixture.url))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap(),
        "ok\n"
    );
    assert!(
        connect_async(format!("{}/ws/ingest", fixture.url.replace("http:", "ws:")))
            .await
            .is_err()
    );
    let mut notifications =
        BufReader::new(UnixStream::connect(fixture.publisher.path()).await.unwrap());
    let mut line = String::new();
    notifications.read_line(&mut line).await.unwrap();
    let mut socket = fixture.socket().await;
    socket.send(Message::Text("{".into())).await.unwrap();
    assert_eq!(message(&mut socket).await["code"], "malformed");
    socket
        .send(Message::Binary(vec![1, 2].into()))
        .await
        .unwrap();
    socket.send(Message::Text(json!({"type":"hello","envId":"env","environment":{"id":"env","platform":"linux","label":"Fixture"},"since":0,"dropped":3}).to_string().into())).await.unwrap();
    socket
        .send(Message::Text(
            json!({"type":"frames","frames":[frame(1,"turn_start")]})
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
    assert_eq!(message(&mut socket).await, json!({"type":"ack","upTo":1}));
    for expected in ["environment_upsert", "agent_upsert", "log_append"] {
        line.clear();
        tokio::time::timeout(Duration::from_secs(2), notifications.read_line(&mut line))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&line).unwrap()["type"],
            expected
        );
    }
    socket
        .send(Message::Text(
            json!({"type":"frames","frames":[frame(1,"turn_start")]})
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
    assert_eq!(message(&mut socket).await["upTo"], 1);
    let mut bad = frame(2, "thinking");
    bad.env_id = "other".into();
    socket
        .send(Message::Text(
            json!({"type":"frames","envId":"other","frames":[bad]})
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
    assert_eq!(message(&mut socket).await["code"], "environment");
    let mut bad = frame(2, "thinking");
    bad.version = "2.0".into();
    socket
        .send(Message::Text(
            json!({"type":"frames","frames":[bad]}).to_string().into(),
        ))
        .await
        .unwrap();
    assert_eq!(message(&mut socket).await["code"], "unsupported_version");
    fixture
        .owner
        .call(|ingestion| {
            assert_eq!(read::last_sequence(ingestion.connection(), "env")?, 1);
            assert_eq!(
                read::events(ingestion.connection(), "agent", 100, 0, None, 0)?.len(),
                1
            );
            let dropped: i64 = ingestion.connection().query_row(
                "SELECT dropped_frames FROM environments WHERE id='env'",
                [],
                |row| row.get(0),
            )?;
            assert_eq!(dropped, 3);
            Ok(())
        })
        .await
        .unwrap();
    fixture.shutdown().await;
    assert!(matches!(
        tokio::time::timeout(Duration::from_secs(1), socket.next()).await,
        Ok(None) | Ok(Some(Err(_))) | Ok(Some(Ok(Message::Close(_))))
    ));
}

#[tokio::test]
async fn agents_outside_live_views_are_stored_and_removed_from_open_dashboards() {
    let fixture = Fixture::new(Config::default()).await;
    let mut notifications =
        BufReader::new(UnixStream::connect(fixture.publisher.path()).await.unwrap());
    let mut line = String::new();
    notifications.read_line(&mut line).await.unwrap();
    let mut old = frame(1, "turn_start");
    old.agent_id = "old".into();
    old.session_id = "old".into();
    old.timestamp -= read::LIVE_WINDOW_MS + 60_000;
    let mut socket = fixture.socket().await;
    send_json(
        &mut socket,
        json!({"type":"frames","envId":"env","frames":[old, frame(2, "turn_start")]}),
    )
    .await;
    assert_eq!(message(&mut socket).await["upTo"], 2);
    let mut received = Vec::new();
    for _ in 0..4 {
        line.clear();
        tokio::time::timeout(Duration::from_secs(2), notifications.read_line(&mut line))
            .await
            .unwrap()
            .unwrap();
        let event: Value = serde_json::from_str(&line).unwrap();
        let id = event["agentId"].as_str().or(event["agent"]["id"].as_str());
        received.push(format!(
            "{} {}",
            event["type"].as_str().unwrap(),
            id.unwrap()
        ));
    }
    assert_eq!(
        received,
        [
            "agent_removed old",
            "log_append old",
            "agent_upsert agent",
            "log_append agent"
        ]
    );
    fixture
        .owner
        .call(|ingestion| {
            assert_eq!(read::agent(ingestion.connection(), "old", 0)?.id, "old");
            Ok(())
        })
        .await
        .unwrap();
    fixture.shutdown().await;
}

#[tokio::test]
async fn connections_racing_to_deliver_the_same_events_store_them_once() {
    let fixture = Fixture::new(Config::default()).await;
    let mut unsourced = frame(1, "turn_start");
    unsourced.data.usage = Some(TokenUsage {
        input: 5,
        ..Default::default()
    });
    let mut sourced = unsourced.clone();
    sourced.source = Some(EventSource {
        id: "record".into(),
        revision: None,
        updated_at: None,
    });
    let deliver = async |seq: i64, event: &TelemetryFrame| {
        let mut event = event.clone();
        event.seq = seq;
        let mut socket = fixture.socket().await;
        send_json(
            &mut socket,
            json!({"type":"frames","envId":"env","frames":[event]}),
        )
        .await;
        message(&mut socket).await
    };
    // Reconnecting with the same sequence number.
    let acks = tokio::join!(deliver(1, &unsourced), deliver(1, &unsourced));
    assert_eq!((&acks.0["upTo"], &acks.1["upTo"]), (&json!(1), &json!(1)));
    // Restarting under new sequence numbers.
    let acks = tokio::join!(deliver(2, &sourced), deliver(3, &sourced));
    for ack in [acks.0, acks.1] {
        assert_eq!(ack["type"], "ack");
    }
    // If sequence 3 won the race, sequence 2 was skipped by number; this one is not.
    assert_eq!(deliver(4, &sourced).await["upTo"], 4);
    fixture
        .owner
        .call(|ingestion| {
            let events = read::events(ingestion.connection(), "agent", 100, 0, None, 0)?;
            assert_eq!(events.len(), 2);
            let agent = read::agent(ingestion.connection(), "agent", 0)?;
            assert_eq!(agent.activity.usage.input, 10);
            Ok(())
        })
        .await
        .unwrap();
    fixture.shutdown().await;
}

#[tokio::test]
async fn failures_never_acknowledge_or_partially_commit_and_http_mutations_are_typed() {
    let fixture = Fixture::new(Config {
        idle_grace: Duration::ZERO,
        ..Default::default()
    })
    .await;
    fixture.owner.call(|ingestion|{ingestion.connection().execute_batch("CREATE TRIGGER reject_events BEFORE INSERT ON telemetry_events BEGIN SELECT RAISE(ABORT,'controlled failure'); END;")?;Ok(())}).await.unwrap();
    let mut socket = fixture.socket().await;
    socket
        .send(Message::Text(
            json!({"type":"frames","envId":"env","frames":[frame(1,"turn_start")]})
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
    let refused = message(&mut socket).await;
    assert_eq!(refused["type"], "error");
    assert_eq!(refused["rejected"], 1);
    fixture
        .owner
        .call(|ingestion| {
            assert_eq!(read::last_sequence(ingestion.connection(), "env")?, 0);
            assert!(read::agent(ingestion.connection(), "agent", 0).is_err());
            ingestion
                .connection()
                .execute_batch("DROP TRIGGER reject_events")?;
            Ok(())
        })
        .await
        .unwrap();
    socket.send(Message::Text(json!({"type":"frames","envId":"env","frames":[frame(1,"turn_start"),frame(2,"turn_end")]}).to_string().into())).await.unwrap();
    assert_eq!(message(&mut socket).await["upTo"], 2);
    let client = reqwest::Client::new();
    let base = format!("{}/api/v1/internal/agents", fixture.url);
    assert_eq!(
        client
            .patch(format!("{base}/agent"))
            .json(&json!({"isHidden":true}))
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
    let result = client
        .patch(format!("{base}/agent"))
        .bearer_auth("fixture-token")
        .json(&json!({"isHidden":true,"dismissCompletion":true}))
        .send()
        .await
        .unwrap();
    assert_eq!(result.status(), 200);
    let agent: AgentState = result.json().await.unwrap();
    assert!(agent.is_hidden);
    assert_eq!(agent.activity.has_unseen_completion, None);
    for body in [
        json!({}),
        json!({"acknowledgeCompletion":true}),
        json!({"dismissCompletion":false}),
    ] {
        assert_eq!(
            client
                .patch(format!("{base}/agent"))
                .bearer_auth("fixture-token")
                .json(&body)
                .send()
                .await
                .unwrap()
                .status(),
            400
        );
    }
    assert_eq!(
        client
            .patch(format!("{base}/agent"))
            .bearer_auth("fixture-token")
            .body("{")
            .send()
            .await
            .unwrap()
            .status(),
        400
    );
    assert_eq!(
        client
            .patch(format!("{base}/missing"))
            .bearer_auth("fixture-token")
            .json(&json!({"isHidden":false}))
            .send()
            .await
            .unwrap()
            .status(),
        404
    );
    assert_eq!(
        client
            .patch(format!("{base}/agent"))
            .bearer_auth("fixture-token")
            .json(&json!({"isHidden":false}))
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    assert_eq!(
        client
            .patch(format!("{base}/agent"))
            .bearer_auth("fixture-token")
            .json(&json!({"dismissCompletion":true}))
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    for suffix in ["visibility", "dismiss-completion"] {
        assert_eq!(
            client
                .patch(format!("{base}/agent/{suffix}"))
                .bearer_auth("fixture-token")
                .json(&json!({"isHidden":false,"dismissCompletion":true}))
                .send()
                .await
                .unwrap()
                .status(),
            404
        );
    }
    assert_eq!(
        client
            .post(format!("{base}/agent/focus"))
            .bearer_auth("fixture-token")
            .send()
            .await
            .unwrap()
            .status(),
        503
    );
    assert_eq!(
        client
            .post(format!("{base}/missing/focus"))
            .bearer_auth("fixture-token")
            .send()
            .await
            .unwrap()
            .status(),
        404
    );
    fixture.shutdown().await;
}

#[tokio::test]
async fn focus_resolves_real_herdr_rpc_and_distinguishes_service_and_storage_failures() {
    use std::sync::atomic::{AtomicU8, Ordering};
    use tokio::io::AsyncWriteExt;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let sessions = root.join("pi/project");
    std::fs::create_dir_all(&sessions).unwrap();
    std::fs::write(
        sessions.join("session.jsonl"),
        format!("{}\n", json!({"type":"session","id":"session","version":3,"cwd":root,"timestamp":"2026-10-14T20:00:00Z"})),
    ).unwrap();
    let watcher = agent_watcher::Config {
        harnesses: vec![agent_watcher::Harness::Pi],
        pi_sessions_dir: root.join("pi"),
        process_snapshot_provider: Arc::new(move |_: &tokio_util::sync::CancellationToken| {
            use agent_watcher::scanner::{ProcessMeta, ProcessSnapshot};
            Ok(ProcessSnapshot::from_processes([ProcessMeta {
                pid: std::process::id() as i32,
                name: "pi".into(),
                alive: true,
                cwd: root.clone(),
                create_time: 1,
                ..Default::default()
            }]))
        }),
        ..Default::default()
    };
    let fixture = Fixture::start(dir, Config::default(), "fixture-token", watcher).await;
    let env = agent_common::machine::local_environment_id().unwrap();
    let local_env = env.clone();
    fixture
        .owner
        .call(move |ingestion| {
            let mut local = frame(1, "turn_start");
            local.env_id = local_env.clone();
            local.environment.id = local_env.clone();
            ingestion.process_frames(
                &local_env,
                &[local],
                agent_ingester::receiver::wall_time(),
            )?;
            let mut remote = frame(1, "turn_start");
            remote.agent_id = "lookalike".into();
            ingestion.process_frames("env", &[remote], agent_ingester::receiver::wall_time())
        })
        .await
        .unwrap();
    let listener = tokio::net::UnixListener::bind(fixture._dir.path().join("herdr.sock")).unwrap();
    let mode = Arc::new(AtomicU8::new(0));
    let state = mode.clone();
    let server = tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let mut stream = BufReader::new(stream);
            let mut line = String::new();
            stream.read_line(&mut line).await.unwrap();
            let request: Value = serde_json::from_str(&line).unwrap();
            let method = request["method"].as_str().unwrap();
            let result = match method {
                "ping" => json!({"ok":true}),
                "pane.list" if state.load(Ordering::SeqCst) == 1 => json!([]),
                "pane.list" => json!({"panes":[{"pane_id":"p","workspace_id":"w","tab_id":"t"}]}),
                "pane.process_info" => json!({"foreground_processes":[{"pid":std::process::id()}]}),
                "pane.focus" => {
                    assert_eq!(request["params"]["pane_id"], "p");
                    json!({"ok":true})
                }
                _ => panic!("unexpected RPC"),
            };
            let response = if (state.load(Ordering::SeqCst) == 2 && method == "pane.list")
                || (state.load(Ordering::SeqCst) == 3 && method == "pane.focus")
            {
                json!({"id":request["id"],"error":{"code":7,"message":"controlled RPC failure"}})
            } else {
                json!({"id":request["id"],"result":result})
            };
            stream
                .get_mut()
                .write_all(format!("{response}\n").as_bytes())
                .await
                .unwrap();
        }
    });
    let client = reqwest::Client::new();
    let url = format!("{}/api/v1/internal/agents/agent/focus", fixture.url);
    let unauthorized = client.post(&url).send().await.unwrap();
    assert_eq!(unauthorized.status(), 401);
    assert_eq!(
        unauthorized.json::<Value>().await.unwrap()["error"],
        "unauthorized"
    );
    assert_eq!(
        client
            .post(url.replace("/agent/focus", "/lookalike/focus"))
            .bearer_auth("fixture-token")
            .send()
            .await
            .unwrap()
            .status(),
        503
    );
    let success = client
        .post(&url)
        .bearer_auth("fixture-token")
        .send()
        .await
        .unwrap();
    assert_eq!(success.status(), 200);
    assert_eq!(
        success.json::<Value>().await.unwrap(),
        json!({"ok":true,"paneId":"p","workspaceId":"w","tabId":"t"})
    );
    for (scenario, status, description) in [
        (1, 404, "no matching"),
        (2, 503, "unavailable"),
        (3, 502, "unknown"),
    ] {
        mode.store(scenario, Ordering::SeqCst);
        let response = client
            .post(&url)
            .bearer_auth("fixture-token")
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), status);
        assert!(
            response.json::<Value>().await.unwrap()["error"]
                .as_str()
                .unwrap()
                .contains(description)
        );
    }
    fixture.owner.call(|ingestion| {
        ingestion.connection().execute_batch("CREATE TRIGGER reject_change BEFORE UPDATE ON agents BEGIN SELECT RAISE(ABORT,'controlled update failure'); END;")?;
        Ok(())
    }).await.unwrap();
    let response = client
        .patch(format!("{}/api/v1/internal/agents/agent", fixture.url))
        .bearer_auth("fixture-token")
        .json(&json!({"isHidden":true}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 500);
    fixture
        .owner
        .call(move |ingestion| {
            assert!(!read::agent(ingestion.connection(), "agent", 0)?.is_hidden);
            ingestion
                .connection()
                .execute_batch("DROP TRIGGER reject_change")?;
            let mut local = frame(2, "run_exited");
            local.env_id = env.clone();
            local.environment.id = env.clone();
            ingestion.process_frames(&env, &[local], agent_ingester::receiver::wall_time())?;
            Ok(())
        })
        .await
        .unwrap();
    let response = client
        .post(&url)
        .bearer_auth("fixture-token")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 409);
    assert_eq!(
        response.json::<Value>().await.unwrap()["error"],
        "agent is exited"
    );
    fixture.shutdown().await;
    server.abort();
}

fn unauthorized(result: Result<Socket, tungstenite::Error>) -> bool {
    matches!(result, Err(tungstenite::Error::Http(response)) if response.status() == 401)
}

async fn acknowledged(socket: &mut Socket, seq: i64) {
    socket
        .send(Message::Text(
            json!({"type":"frames","envId":"env","frames":[frame(seq,"turn_start")]})
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
    assert_eq!(message(socket).await, json!({"type":"ack","upTo":seq}));
}

#[tokio::test]
async fn token_routes_require_the_operator_token_and_validate_requests() {
    let fixture = Fixture::new(Config::default()).await;
    let http = reqwest::Client::new();
    let base = format!("{}/api/v1/internal/tokens", fixture.url);
    let create = |body: String| {
        http.post(&base)
            .bearer_auth("fixture-token")
            .body(body)
            .send()
    };
    let denied = http.get(&base).send().await.unwrap();
    assert_eq!(denied.status(), 401);
    assert_eq!(denied.headers()["cache-control"], "no-store");
    assert_eq!(
        denied.json::<Value>().await.unwrap(),
        json!({"error":"unauthorized"})
    );
    let created = create(json!({"label":"  devbox  "}).to_string())
        .await
        .unwrap();
    assert_eq!(created.status(), 201);
    assert_eq!(created.headers()["cache-control"], "no-store");
    let created: Value = created.json().await.unwrap();
    let secret = created["secret"].as_str().unwrap().to_owned();
    let id = created["token"]["id"].as_str().unwrap().to_owned();
    assert_eq!(secret.len(), 47);
    assert!(secret.starts_with("ast_"));
    assert!(
        secret[4..]
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    );
    assert_eq!(id.len(), 16);
    assert!(id.bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert_eq!(created["token"]["label"], "devbox");
    assert_eq!(created["token"]["lastUsedAt"], Value::Null);
    assert_eq!(created["token"]["revokedAt"], Value::Null);
    assert!(created["token"]["createdAt"].as_i64().unwrap() > 0);
    let long = "é".repeat(64);
    let accepted: Value = create(json!({ "label": long }).to_string())
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(accepted["token"]["label"], long);
    assert_ne!(accepted["secret"], created["secret"]);
    for (body, error) in [
        ("{".to_owned(), "invalid request body"),
        ("{}".to_owned(), "invalid request body"),
        (json!({"label":7}).to_string(), "invalid request body"),
        (
            json!({"label":"   "}).to_string(),
            "label must be 1-64 characters",
        ),
        (
            json!({ "label": "x".repeat(65) }).to_string(),
            "label must be 1-64 characters",
        ),
    ] {
        let response = create(body).await.unwrap();
        assert_eq!(response.status(), 400);
        assert_eq!(
            response.json::<Value>().await.unwrap(),
            json!({ "error": error })
        );
    }

    // Stored tokens never authorize internal routes.
    for request in [
        http.get(&base),
        http.post(&base).body(json!({"label":"x"}).to_string()),
        http.delete(format!("{base}/{id}")),
        http.patch(format!("{}/api/v1/internal/agents/agent", fixture.url))
            .body(json!({"isHidden":true}).to_string()),
    ] {
        assert_eq!(
            request.bearer_auth(&secret).send().await.unwrap().status(),
            401
        );
    }

    let listed = http
        .get(&base)
        .bearer_auth("fixture-token")
        .send()
        .await
        .unwrap();
    assert_eq!(listed.headers()["cache-control"], "no-store");
    let listed: Value = listed.json().await.unwrap();
    let tokens = listed["tokens"].as_array().unwrap();
    assert_eq!(tokens.len(), 2);
    assert!(tokens.iter().all(|token| token.get("secret").is_none()));
    assert!(!listed.to_string().contains(&secret));

    let missing = http
        .delete(format!("{base}/missing"))
        .bearer_auth("fixture-token")
        .send()
        .await
        .unwrap();
    assert_eq!(missing.status(), 404);
    assert_eq!(missing.headers()["cache-control"], "no-store");
    assert_eq!(
        missing.json::<Value>().await.unwrap(),
        json!({"error":"token not found"})
    );
    fixture.shutdown().await;
}

#[tokio::test]
async fn stored_tokens_authenticate_ingest_until_revocation_closes_their_connections() {
    let fixture = Fixture::new(Config::default()).await;
    let http = reqwest::Client::new();
    let base = format!("{}/api/v1/internal/tokens", fixture.url);
    let created: Value = http
        .post(&base)
        .bearer_auth("fixture-token")
        .body(json!({"label":"devbox"}).to_string())
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let secret = created["secret"].as_str().unwrap().to_owned();
    let id = created["token"]["id"].as_str().unwrap().to_owned();

    for bearer in [
        "ast_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
        "ast_short",
        "",
    ] {
        assert!(unauthorized(fixture.socket_with(bearer).await));
    }
    let before = agent_ingester::receiver::wall_time();
    let mut stored = fixture.socket_with(&secret).await.unwrap();
    let mut operator = fixture.socket().await;
    acknowledged(&mut stored, 1).await;
    acknowledged(&mut operator, 2).await;
    let token = fixture
        .owner
        .call(|ingestion| {
            Ok(agent_status_store::read::ingest_tokens(
                ingestion.connection(),
            )?)
        })
        .await
        .unwrap()
        .remove(0);
    assert!(token.last_used_at.unwrap() >= before);

    let revoked = http
        .delete(format!("{base}/{id}"))
        .bearer_auth("fixture-token")
        .send()
        .await
        .unwrap();
    assert_eq!(revoked.status(), 200);
    assert_eq!(revoked.headers()["cache-control"], "no-store");
    let revoked: Value = revoked.json().await.unwrap();
    let revoked_at = revoked["revokedAt"].as_i64().unwrap();
    assert_eq!(revoked["id"], id.as_str());
    // The revoked connection ends; the operator connection keeps ingesting.
    let closed = tokio::time::timeout(Duration::from_secs(3), stored.next())
        .await
        .unwrap();
    assert!(!matches!(closed, Some(Ok(Message::Text(_)))));
    acknowledged(&mut operator, 3).await;
    assert!(unauthorized(fixture.socket_with(&secret).await));

    let again: Value = http
        .delete(format!("{base}/{id}"))
        .bearer_auth("fixture-token")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(again["revokedAt"].as_i64(), Some(revoked_at));
    drop(operator);
    // A known token whose lookup cannot reach storage is unavailable, not unauthorized.
    let active: Value = http
        .post(&base)
        .bearer_auth("fixture-token")
        .body(json!({"label":"laptop"}).to_string())
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    fixture.owner.shutdown().await.unwrap();
    assert!(unauthorized(fixture.socket_with(&secret).await));
    assert!(matches!(
        fixture.socket_with(active["secret"].as_str().unwrap()).await,
        Err(tungstenite::Error::Http(response)) if response.status() == 503
    ));
    fixture.shutdown().await;
}

#[tokio::test]
async fn token_management_stays_authenticated_when_the_operator_token_is_empty() {
    let fixture = Fixture::with_token(Config::default(), "").await;
    let http = reqwest::Client::new();
    let base = format!("{}/api/v1/internal/tokens", fixture.url);
    for authorization in [None, Some("Bearer "), Some("Bearer anything")] {
        for request in [
            http.get(&base),
            http.post(&base).body(json!({"label":"x"}).to_string()),
            http.delete(format!("{base}/abc")),
        ] {
            let request = match authorization {
                Some(value) => request.header("Authorization", value),
                None => request,
            };
            let response = request.send().await.unwrap();
            assert_eq!(response.status(), 401);
            assert_eq!(response.headers()["cache-control"], "no-store");
            assert_eq!(
                response.json::<Value>().await.unwrap(),
                json!({"error":"unauthorized"})
            );
        }
    }
    let listed = fixture
        .owner
        .call(|ingestion| {
            Ok(agent_status_store::read::ingest_tokens(
                ingestion.connection(),
            )?)
        })
        .await
        .unwrap();
    assert!(listed.is_empty());
    // Agent controls keep their documented open behaviour with an empty operator token.
    let patched = http
        .patch(format!("{}/api/v1/internal/agents/missing", fixture.url))
        .body(json!({"isHidden":true}).to_string())
        .send()
        .await
        .unwrap();
    assert_eq!(patched.status(), 404);
    fixture.shutdown().await;
}

#[tokio::test]
async fn unknown_ingest_secrets_are_rejected_without_waiting_for_the_database_owner() {
    let fixture = Fixture::new(Config::default()).await;
    // A token written before any handshake is found by the lazy digest load.
    let secret = format!("ast_{}", "B".repeat(43));
    let stored = secret.clone();
    fixture
        .owner
        .call(move |ingestion| ingestion.create_token("0123456789abcdef", "seeded", &stored, 1))
        .await
        .unwrap();
    let mut socket = fixture.socket_with(&secret).await.unwrap();
    acknowledged(&mut socket, 1).await;
    drop(socket);
    fixture.receiver.load_tokens().await.unwrap();

    // Occupy the single database owner; a forged secret must still be refused promptly.
    let (release, blocked) = std::sync::mpsc::channel::<()>();
    let (entered, started) = tokio::sync::oneshot::channel();
    let owner = fixture.owner.clone();
    let occupied = tokio::spawn(async move {
        owner
            .call(move |_| {
                let _ = entered.send(());
                let _ = blocked.recv();
                Ok(())
            })
            .await
    });
    started.await.unwrap();
    let forged = format!("ast_{}", "A".repeat(43));
    let refused = tokio::time::timeout(Duration::from_secs(2), fixture.socket_with(&forged))
        .await
        .expect("forged secret waited for the database owner");
    assert!(unauthorized(refused));
    release.send(()).unwrap();
    occupied.await.unwrap().unwrap();
    fixture.shutdown().await;
}

async fn send_json(socket: &mut Socket, value: Value) {
    socket
        .send(Message::Text(value.to_string().into()))
        .await
        .unwrap();
}

async fn focus_connection(
    fixture: &Fixture,
    credential: &str,
    environment: &str,
    since: i64,
) -> Socket {
    let mut socket = fixture.socket_with(credential).await.unwrap();
    send_json(
        &mut socket,
        json!({
            "type":"hello", "envId":environment, "environment":{"id":environment,"platform":"linux"},
            "herdrFocusV1":true, "since":since
        }),
    )
    .await;
    assert_eq!(
        message(&mut socket).await,
        json!({"type":"herdr_focus_ready","herdrFocusV1":true})
    );
    socket
}

async fn focus_frame(socket: &mut Socket, environment: &str, seq: i64, event: &str, pid: i64) {
    let mut update = frame(seq, event);
    update.agent_id = format!("{environment}:pi:session");
    update.env_id = environment.into();
    update.environment.id = environment.into();
    update.pid = pid;
    send_json(socket, json!({"type":"frames", "frames":[update]})).await;
    assert_eq!(message(socket).await, json!({"type":"ack","upTo":seq}));
}

async fn focus_presence(socket: &mut Socket, pid: i64, seq: i64) {
    send_json(socket, json!({
        "type":"herdr_focus_presence",
        "focusPresence":[{"session":{"sessionId":"session","harness":"pi","pid":pid},"processStartedAt":42}]
    })).await;
    // Use a replayed telemetry ACK as a barrier without giving the socket fresh evidence.
    focus_frame(socket, "workstation", seq, "turn_start", pid).await;
}

async fn issue_focus_credential(fixture: &Fixture) -> (String, String) {
    let created: Value = reqwest::Client::new()
        .post(format!("{}/api/v1/internal/tokens", fixture.url))
        .bearer_auth("fixture-token")
        .json(&json!({"label":"fixture"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    (
        created["token"]["id"].as_str().unwrap().into(),
        created["secret"].as_str().unwrap().into(),
    )
}

fn remote_focus(
    fixture: &Fixture,
    environment: &str,
) -> tokio::task::JoinHandle<reqwest::Response> {
    let url = format!(
        "{}/api/v1/internal/agents/{environment}:pi:session/focus",
        fixture.url
    );
    tokio::spawn(async move {
        reqwest::Client::new()
            .post(url)
            .bearer_auth("fixture-token")
            .send()
            .await
            .unwrap()
    })
}

async fn reply_focused(socket: &mut Socket, request: &Value) {
    send_json(
        socket,
        json!({
            "type":"herdr_focus_result",
            "focusResult":{"sequence":request["sequence"],"runId":request["runId"],
                "outcome":{"status":"focused","paneId":"p","workspaceId":"w","tabId":"t"}}
        }),
    )
    .await;
}

#[tokio::test]
async fn focus_follows_only_committed_current_run_evidence_on_its_authenticated_socket() {
    let fixture = Fixture::new(Config::default()).await;
    let (_, credential) = issue_focus_credential(&fixture).await;
    let (_, other_credential) = issue_focus_credential(&fixture).await;
    let mut correct = focus_connection(&fixture, &credential, "workstation", 0).await;
    let mut other = focus_connection(&fixture, &other_credential, "other", 0).await;
    focus_frame(&mut correct, "workstation", 1, "run_started", 41).await;
    focus_frame(&mut other, "other", 1, "run_started", 41).await;

    let result = remote_focus(&fixture, "workstation");
    let request = message(&mut correct).await;
    assert_eq!(request["type"], "herdr_focus_request");
    let request = &request["focusRequest"];
    assert_eq!(
        request["session"],
        json!({"sessionId":"session","harness":"pi","pid":41})
    );
    assert!(request.get("command").is_none());
    assert!(
        tokio::time::timeout(Duration::from_millis(40), other.next())
            .await
            .is_err()
    );

    reply_focused(&mut other, request).await;
    send_json(&mut correct, json!({
        "type":"herdr_focus_result",
        "focusResult":{"sequence":request["sequence"],"runId":"stale","outcome":{"status":"no_target"}}
    })).await;
    focus_frame(&mut correct, "workstation", 2, "turn_start", 41).await;
    assert!(!result.is_finished());
    reply_focused(&mut correct, request).await;
    assert_eq!(
        result.await.unwrap().json::<Value>().await.unwrap(),
        json!({"ok":true,"paneId":"p","workspaceId":"w","tabId":"t"})
    );

    // A competing credential cannot gain focus access by reporting a new run.
    let mut competitor = focus_connection(&fixture, &other_credential, "workstation", 2).await;
    focus_frame(&mut competitor, "workstation", 3, "run_started", 42).await;
    assert_eq!(
        remote_focus(&fixture, "workstation")
            .await
            .unwrap()
            .status(),
        503
    );
    focus_frame(&mut correct, "workstation", 4, "run_started", 43).await;
    let result = remote_focus(&fixture, "workstation");
    let new = message(&mut correct).await;
    assert_ne!(new["focusRequest"]["runId"], request["runId"]);
    assert_eq!(new["focusRequest"]["session"]["pid"], 43);
    reply_focused(&mut correct, &new["focusRequest"]).await;
    assert_eq!(result.await.unwrap().status(), 200);

    let result = remote_focus(&fixture, "workstation");
    let _ = message(&mut correct).await;
    let start = std::time::Instant::now();
    assert_eq!(result.await.unwrap().status(), 504);
    assert!(start.elapsed() < Duration::from_secs(5));
    drop(correct);
    fixture.shutdown().await;
}

#[tokio::test]
async fn idle_presence_recovers_after_database_restart_and_rotates_only_after_revocation() {
    let fixture = Fixture::new(Config::default()).await;
    let (id, credential) = issue_focus_credential(&fixture).await;
    let (_, successor) = issue_focus_credential(&fixture).await;

    let mut observer = focus_connection(&fixture, &credential, "workstation", 0).await;
    focus_frame(&mut observer, "workstation", 1, "run_started", 41).await;
    fixture
        .owner
        .call(|ingestion| {
            // Emulate two idle days and the scheduled event pruning while retaining the run.
            ingestion
                .connection()
                .execute("UPDATE telemetry_events SET timestamp=0", [])?;
            ingestion.prune(agent_ingester::receiver::wall_time())?;
            let db = ingestion.connection();
            assert_eq!(
                db.query_row("SELECT COUNT(*) FROM telemetry_events", [], |row| row
                    .get::<_, i64>(0))?,
                0
            );
            Ok(())
        })
        .await
        .unwrap();
    drop(observer);
    let directory = fixture.stop().await;
    let fixture = Fixture::start(
        directory,
        Config::default(),
        "fixture-token",
        Default::default(),
    )
    .await;
    let mut wrong = focus_connection(&fixture, &successor, "workstation", 1).await;
    focus_presence(&mut wrong, 41, 1).await;
    assert_eq!(
        remote_focus(&fixture, "workstation")
            .await
            .unwrap()
            .status(),
        503
    );

    let mut observer = focus_connection(&fixture, &credential, "workstation", 1).await;
    focus_frame(&mut observer, "workstation", 1, "run_started", 41).await;
    assert_eq!(
        remote_focus(&fixture, "workstation")
            .await
            .unwrap()
            .status(),
        503
    );
    focus_presence(&mut observer, 41, 1).await;
    let mut replacement = focus_connection(&fixture, &credential, "workstation", 1).await;
    focus_presence(&mut replacement, 41, 1).await;
    drop(observer);
    let result = remote_focus(&fixture, "workstation");
    let request = message(&mut replacement).await;
    assert_eq!(request["focusRequest"]["processStartedAt"], 42);
    reply_focused(&mut replacement, &request["focusRequest"]).await;
    assert_eq!(result.await.unwrap().status(), 200);

    let result = remote_focus(&fixture, "workstation");
    let _ = message(&mut replacement).await;
    let revoked = reqwest::Client::new()
        .delete(format!("{}/api/v1/internal/tokens/{id}", fixture.url))
        .bearer_auth("fixture-token")
        .send()
        .await
        .unwrap();
    assert!(revoked.status().is_success());
    assert_eq!(result.await.unwrap().status(), 502);
    assert_eq!(
        remote_focus(&fixture, "workstation")
            .await
            .unwrap()
            .status(),
        503
    );
    drop(wrong);
    let mut rotated = focus_connection(&fixture, &successor, "workstation", 1).await;
    focus_presence(&mut rotated, 41, 1).await;
    let result = remote_focus(&fixture, "workstation");
    let request = message(&mut rotated).await;
    reply_focused(&mut rotated, &request["focusRequest"]).await;
    assert_eq!(result.await.unwrap().status(), 200);
    fixture.shutdown().await;
}

#[tokio::test]
async fn focus_follows_a_copied_session_and_each_machine_keeps_its_own_credential() {
    let session = "0199c0de-1111-7222-8333-444455556666";
    let send = async |socket: &mut Socket, environment: &str, seq: i64, event: &str, pid: i64| {
        let mut event = frame(seq, event);
        event.env_id = environment.into();
        event.environment.id = environment.into();
        event.session_id = session.into();
        event.agent_id = format!("{environment}:pi:{session}");
        event.pid = pid;
        send_json(
            socket,
            json!({"type":"frames","envId":environment,"frames":[event]}),
        )
        .await;
        assert_eq!(message(socket).await["type"], "ack");
    };
    let focus = |fixture: &Fixture| {
        let url = format!(
            "{}/api/v1/internal/agents/laptop:pi:{session}/focus",
            fixture.url
        );
        tokio::spawn(async move {
            let client = reqwest::Client::new();
            client
                .post(url)
                .bearer_auth("fixture-token")
                .send()
                .await
                .unwrap()
        })
    };
    for server_connects_first in [false, true] {
        let fixture = Fixture::new(Config::default()).await;
        let (_, laptop_token) = issue_focus_credential(&fixture).await;
        let (_, server_token) = issue_focus_credential(&fixture).await;
        let (mut laptop, mut server);
        if server_connects_first {
            server = focus_connection(&fixture, &server_token, "server", 0).await;
            laptop = focus_connection(&fixture, &laptop_token, "laptop", 0).await;
        } else {
            laptop = focus_connection(&fixture, &laptop_token, "laptop", 0).await;
            server = focus_connection(&fixture, &server_token, "server", 0).await;
        }
        send(&mut laptop, "laptop", 1, "turn_start", 41).await;
        tokio::time::sleep(Duration::from_millis(5)).await;
        send(&mut server, "server", 1, "run_started", 42).await;
        send(&mut server, "server", 2, "turn_start", 42).await;
        let result = focus(&fixture);
        let request = message(&mut server).await;
        assert_eq!(request["focusRequest"]["session"]["pid"], 42);
        reply_focused(&mut server, &request["focusRequest"]).await;
        assert_eq!(
            result.await.unwrap().status(),
            200,
            "{server_connects_first}"
        );

        // Continuing the session must not let the server's credential speak for the laptop.
        let mut imposter = focus_connection(&fixture, &server_token, "laptop", 1).await;
        tokio::time::sleep(Duration::from_millis(5)).await;
        send(&mut imposter, "laptop", 2, "turn_start", 43).await;
        assert_eq!(focus(&fixture).await.unwrap().status(), 503);
        tokio::time::sleep(Duration::from_millis(5)).await;
        send(&mut laptop, "laptop", 3, "run_started", 44).await;
        let result = focus(&fixture);
        let request = message(&mut laptop).await;
        reply_focused(&mut laptop, &request["focusRequest"]).await;
        assert_eq!(result.await.unwrap().status(), 200);
        fixture.shutdown().await;
    }
}

#[tokio::test]
async fn frames_that_a_busy_database_could_not_store_are_never_acknowledged_by_later_ones() {
    let fixture = Fixture::new(Config::default()).await;
    fixture
        .owner
        .call(|ingestion| {
            ingestion
                .connection()
                .busy_timeout(Duration::from_millis(10))?;
            Ok(())
        })
        .await
        .unwrap();
    let mut socket = fixture.socket().await;
    let other = rusqlite::Connection::open(fixture._dir.path().join("data.db")).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    // The observer sends without waiting for replies.
    for seq in [1, 2] {
        send_json(
            &mut socket,
            json!({"type":"frames","envId":"env","frames":[frame(seq, "turn_start")]}),
        )
        .await;
    }
    let failed = message(&mut socket).await;
    assert_eq!(failed["code"], "storage");
    assert!(failed["rejected"].is_null(), "the observer resends it");
    other.execute_batch("ROLLBACK").unwrap();
    assert!(
        !matches!(
            tokio::time::timeout(Duration::from_secs(3), socket.next()).await,
            Err(_) | Ok(Some(Ok(Message::Text(_))))
        ),
        "the connection closes without another reply"
    );
    let mut socket = fixture.socket().await;
    send_json(
        &mut socket,
        json!({"type":"frames","envId":"env","frames":[frame(1, "turn_start"), frame(2, "turn_start")]}),
    )
    .await;
    assert_eq!(message(&mut socket).await["upTo"], 2);
    fixture.shutdown().await;
}

#[tokio::test]
async fn frames_that_cannot_be_decoded_are_named_so_that_the_observer_can_report_them() {
    let fixture = Fixture::new(Config::default()).await;
    let mut socket = fixture.socket().await;
    let deep = format!("{}{}", "[".repeat(200), "]".repeat(200));
    let text = format!(r#"{{"type":"frames","frames":[{{"seq":6}},{{"seq":7,"data":{deep}}}]}}"#);
    socket.send(Message::Text(text.into())).await.unwrap();
    let refused = message(&mut socket).await;
    assert_eq!(refused["code"], "malformed");
    assert_eq!(refused["rejected"], 7);
    fixture.shutdown().await;
}
