use agent_common::types::*;
use agent_ingester::{
    classifier::Config, herdr, ingestion::Ingestion, notify::Publisher, owner::Owner,
    receiver::Receiver, summarizer::Summarizer,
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
        let dir = tempfile::tempdir().unwrap();
        let owner =
            Owner::start(Ingestion::open(dir.path().join("data.db"), config).unwrap()).unwrap();
        let publisher = Arc::new(
            Publisher::bind(dir.path().join("notify.sock"))
                .await
                .unwrap(),
        );
        let summary = Arc::new(Summarizer::new(Default::default()).await.unwrap());
        let receiver = Receiver::new(
            owner.clone(),
            publisher.clone(),
            summary,
            token.into(),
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
        Ok(connect_async(request).await?.0)
    }
    async fn shutdown(self) {
        self.receiver.shutdown().await;
        self.task.await.unwrap();
        self.publisher.shutdown().await.unwrap();
        self.owner.shutdown().await.unwrap();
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
    assert_eq!(message(&mut socket).await["type"], "error");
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
    let fixture = Fixture::new(Config::default()).await;
    fixture
        .owner
        .call(|ingestion| {
            ingestion.process_frames(
                "env",
                &[frame(1, "turn_start")],
                agent_ingester::receiver::wall_time(),
            )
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
        (2, 500, "locating"),
        (3, 500, "focusing"),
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
        .call(|ingestion| {
            assert!(!read::agent(ingestion.connection(), "agent", 0)?.is_hidden);
            ingestion
                .connection()
                .execute_batch("DROP TRIGGER reject_change")?;
            ingestion.process_frames(
                "env",
                &[frame(2, "run_exited")],
                agent_ingester::receiver::wall_time(),
            )?;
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
