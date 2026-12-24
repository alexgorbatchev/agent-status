//! Authenticated telemetry and internal mutation endpoints.
mod focus;
mod http;
mod tokens;
mod websocket;
use crate::{
    dispatch::Dispatcher, herdr, ingestion::Batch, notify::Publisher, owner::Owner,
    summarizer::Summarizer,
};
use agent_common::{
    local_focus::LocalFocus,
    machine,
    types::{Retention, ServerEvent},
};
use agent_status_store::read::LIVE_WINDOW_MS;
use axum::{
    Router,
    extract::DefaultBodyLimit,
    http::HeaderValue,
    middleware,
    routing::{any, delete, get, patch, post},
};
use std::sync::Arc;
use tokio_util::{sync::CancellationToken, task::TaskTracker};

/// What observers learn about the database when they connect.
pub struct Database {
    pub id: HeaderValue,
    pub retention: Retention,
}

struct Inner {
    owner: Owner,
    publisher: Arc<Publisher>,
    summaries: Dispatcher,
    token: String,
    database: Database,
    local: LocalFocus,
    local_environment: Option<String>,
    focus: Arc<focus::Broker>,
    cancel: CancellationToken,
    connections: TaskTracker,
    tokens: Arc<tokens::Registry>,
}
#[derive(Clone)]
pub struct Receiver(Arc<Inner>);
impl Receiver {
    pub fn new(
        owner: Owner,
        publisher: Arc<Publisher>,
        summarizer: Arc<Summarizer>,
        token: String,
        database: Database,
        herdr: Arc<herdr::Client>,
    ) -> Self {
        Self::with_local_focus(
            owner,
            publisher,
            summarizer,
            token,
            database,
            agent_watcher::Config::default(),
            herdr,
        )
    }

    pub fn with_local_focus(
        owner: Owner,
        publisher: Arc<Publisher>,
        summarizer: Arc<Summarizer>,
        token: String,
        database: Database,
        watcher: agent_watcher::Config,
        herdr: Arc<herdr::Client>,
    ) -> Self {
        let summaries = Dispatcher::new(owner.clone(), summarizer, publisher.clone());
        Self(Arc::new(Inner {
            owner,
            publisher,
            summaries,
            token,
            database,
            local: LocalFocus::new(watcher, herdr),
            local_environment: machine::local_environment_id(),
            focus: Arc::default(),
            cancel: CancellationToken::new(),
            connections: TaskTracker::new(),
            tokens: Arc::default(),
        }))
    }
    pub fn router(&self) -> Router {
        let internal = Router::new()
            .route("/api/v1/internal/agents/{id}", patch(http::change))
            .route("/api/v1/internal/agents/{id}/focus", post(http::focus))
            .route_layer(middleware::from_fn_with_state(
                self.clone(),
                http::authorize,
            ));
        let token_routes = Router::new()
            .route(
                "/api/v1/internal/tokens",
                get(tokens::list).post(tokens::create),
            )
            .route("/api/v1/internal/tokens/{id}", delete(tokens::revoke))
            .route_layer(middleware::from_fn_with_state(
                self.clone(),
                tokens::authorize,
            ))
            .route_layer(middleware::map_response(tokens::no_store));
        internal
            .merge(token_routes)
            .route("/ws/ingest", any(websocket::upgrade))
            .route("/healthz", any(|| async { "ok\n" }))
            .layer(DefaultBodyLimit::disable())
            .with_state(self.clone())
    }
    pub fn cancellation_token(&self) -> CancellationToken {
        self.0.cancel.clone()
    }
    pub async fn shutdown(&self) {
        self.0.cancel.cancel();
        self.0.connections.close();
        self.0.summaries.shutdown().await;
        self.0.connections.wait().await;
    }
    pub async fn flush_summaries(&self) {
        self.0.summaries.flush().await;
    }
    pub fn publish_batch(&self, batch: Batch) -> i64 {
        let live_since = wall_time().saturating_sub(LIVE_WINDOW_MS);
        for (index, agent) in batch.updates.into_iter().enumerate() {
            let id = agent.id.clone();
            // Subscribers add any agent they receive, so tell them to drop one outside live views.
            self.publish(if agent.activity.updated_at < live_since {
                ServerEvent {
                    kind: "agent_removed".into(),
                    at: wall_time(),
                    agent_id: id.clone(),
                    ..Default::default()
                }
            } else {
                ServerEvent {
                    kind: "agent_upsert".into(),
                    at: wall_time(),
                    agent: Some(agent),
                    ..Default::default()
                }
            });
            if let Some(frame) = batch.events.get(index) {
                self.publish(ServerEvent {
                    kind: "log_append".into(),
                    at: wall_time(),
                    agent_id: id,
                    event: Some(frame.clone()),
                    ..Default::default()
                });
            }
        }
        self.0.summaries.enqueue(batch.summaries);
        batch.up_to
    }
    fn publish(&self, event: ServerEvent) {
        if let Err(error) = self.0.publisher.publish(&event) {
            tracing::error!(%error,"notification serialization failed");
        }
    }
}
pub fn wall_time() -> i64 {
    crate::notify::now()
}

fn bearer(headers: &axum::http::HeaderMap) -> Option<&str> {
    headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
}
/// Operator-token check only; stored ingest tokens never satisfy it.
fn authorized(headers: &axum::http::HeaderMap, expected: &str) -> bool {
    use subtle::ConstantTimeEq;
    bearer(headers)
        .is_some_and(|provided| bool::from(provided.as_bytes().ct_eq(expected.as_bytes())))
}
