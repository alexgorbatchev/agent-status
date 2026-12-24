use super::*;
use crate::{ingestion, owner};
use agent_common::{
    focus::{MAX_MESSAGE_BYTES, MAX_TARGETS, Outcome},
    types::{IngesterMessage, ObserverMessage, Retention},
};
use axum::{
    extract::{
        State, WebSocketUpgrade,
        ws::{Message, WebSocket, rejection::WebSocketUpgradeRejection},
    },
    http::{HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use tokio::sync::mpsc;

pub(super) async fn upgrade(
    State(receiver): State<Receiver>,
    headers: HeaderMap,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Response {
    // Operator connections are never revoked; stored-token connections close on revocation.
    let principal = if authorized(&headers, &receiver.0.token) {
        None
    } else {
        match receiver.authenticate_stored(&headers).await {
            Ok(Some(principal)) => Some(principal),
            Ok(None) => return (StatusCode::UNAUTHORIZED, "Unauthorized\n").into_response(),
            Err(error) => {
                tracing::error!(%error, "ingest token lookup failed");
                return StatusCode::SERVICE_UNAVAILABLE.into_response();
            }
        }
    };
    if receiver.0.cancel.is_cancelled() {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let upgrade = match upgrade {
        Ok(upgrade) => upgrade,
        Err(rejection) => return rejection.into_response(),
    };
    let guard = receiver.0.connections.token();
    let retention = receiver.0.database.retention;
    let database = receiver.0.database.id.clone();
    let mut response = upgrade
        .max_message_size(64 * 1024 * 1024)
        .max_frame_size(64 * 1024 * 1024)
        .on_failed_upgrade(|error| tracing::debug!(%error,"WebSocket upgrade failed"))
        .on_upgrade(move |socket| async move {
            let _guard = guard;
            receiver.connection(socket, principal).await
        });
    response.headers_mut().insert(
        Retention::HEADER,
        HeaderValue::from_static(retention.as_str()),
    );
    response
        .headers_mut()
        .insert(Retention::DATABASE_HEADER, database);
    response
}
#[derive(Default)]
struct Session {
    environment: String,
    principal: Option<tokens::Principal>,
    focus: Option<(focus::Connection, mpsc::Receiver<focus::Dispatch>)>,
    presence_received: bool,
    pending: Option<focus::Dispatch>,
}

impl Session {
    fn focus_token(&self) -> Option<String> {
        self.focus.as_ref()?;
        self.principal
            .as_ref()
            .map(|principal| principal.id.clone())
    }

    fn is_current(&self, dispatch: &focus::Dispatch) -> bool {
        self.focus.as_ref().is_some_and(|(connection, _)| {
            connection.is_current(&self.environment, &dispatch.request)
        })
    }

    fn receive_result(&mut self, result: agent_common::focus::Result) {
        if self.pending.as_ref().is_some_and(|pending| {
            pending.request.sequence == result.sequence && pending.request.run_id == result.run_id
        }) && let Some(pending) = self.pending.take()
        {
            let outcome = if self.is_current(&pending) {
                result.outcome
            } else {
                Outcome::Unknown
            };
            let _ = pending.result.send(outcome);
        }
    }
}

impl Receiver {
    async fn connection(&self, mut socket: WebSocket, principal: Option<tokens::Principal>) {
        let revoked = principal
            .as_ref()
            .map(|principal| principal.revoked.clone())
            .unwrap_or_default();
        let mut session = Session {
            principal,
            ..Default::default()
        };
        let mut must_reconnect = false;
        loop {
            // Storing a later batch would acknowledge the failed one too. A new connection resends
            // everything after the last acknowledgement.
            if must_reconnect {
                return;
            }
            let response = tokio::select! {
                biased;
                _ = self.0.cancel.cancelled() => return,
                _ = revoked.cancelled() => return,
                message = socket.recv() => {
                    let Some(Ok(message)) = message else { return; };
                    let Message::Text(text) = message else { continue; };
                    match decode(&text) {
                        Ok(message) => {
                            let last = message.frames.last().map_or(0, |frame| frame.seq);
                            match self.message(&mut session, message).await {
                            Ok(response) => response,
                            Err(error) => {
                                must_reconnect = last > 0 && is_retryable(&error);
                                Some(IngesterMessage {
                                    rejected: if must_reconnect { 0 } else { last.max(0) },
                                    ..failure(&error)
                                })
                            }
                            }
                        }
                        Err(_) => Some(IngesterMessage {
                            kind: "error".into(),
                            code: "malformed".into(),
                            rejected: last_sequence(&text),
                            message: "invalid json payload".into(),
                            ..Default::default()
                        }),
                    }
                },
                dispatch = dispatch(&mut session.focus), if session.pending.is_none() => {
                    let Some(dispatch) = dispatch else { return; };
                    if dispatch.result.is_closed()
                        || dispatch.request.expires_at <= wall_time()
                        || !session.is_current(&dispatch)
                    {
                        continue;
                    }
                    let response = IngesterMessage {
                        kind: "herdr_focus_request".into(),
                        focus_request: Some(dispatch.request.clone()),
                        ..Default::default()
                    };
                    session.pending = Some(dispatch);
                    Some(response)
                },
                _ = pending_closed(&mut session.pending), if session.pending.is_some() => {
                    session.pending = None;
                    continue;
                }
            };
            if let Some(response) = response {
                let text =
                    serde_json::to_string(&response).expect("ingester response is serializable");
                let expiry = response
                    .focus_request
                    .as_ref()
                    .map(|request| request.expires_at);
                tokio::select! {
                    biased;
                    _ = self.0.cancel.cancelled() => return,
                    _ = revoked.cancelled() => return,
                    _ = expires(expiry) => return,
                    result = socket.send(Message::Text(text.into())) => if result.is_err() { return; }
                }
            }
        }
    }
    async fn message(
        &self,
        session: &mut Session,
        mut message: ObserverMessage,
    ) -> Result<Option<IngesterMessage>, owner::Error> {
        match message.kind.as_str() {
            "hello" => {
                let id = if message.env_id.is_empty() {
                    message
                        .environment
                        .as_ref()
                        .map(|env| env.id.clone())
                        .unwrap_or_default()
                } else {
                    message.env_id
                };
                if !session.environment.is_empty() && session.environment != id {
                    return Err(ingestion::Error::Environment.into());
                }
                let save_id = id.clone();
                let environment = self
                    .0
                    .owner
                    .call(move |ingestion| {
                        ingestion.accept_hello(
                            message.environment,
                            &save_id,
                            message.since,
                            message.dropped,
                            wall_time(),
                        )
                    })
                    .await?;
                session.environment = id;
                if let Some(environment) = environment {
                    self.publish(ServerEvent {
                        kind: "environment_upsert".into(),
                        at: wall_time(),
                        environment: Some(environment),
                        ..Default::default()
                    });
                }
                if message.herdr_focus_v1
                    && session.focus.is_none()
                    && let Some(principal) = &session.principal
                {
                    session.focus = Some(
                        self.0
                            .focus
                            .connect(principal.id.clone(), principal.revoked.clone()),
                    );
                    return Ok(Some(IngesterMessage {
                        kind: "herdr_focus_ready".into(),
                        herdr_focus_v1: true,
                        ..Default::default()
                    }));
                }
                Ok(None)
            }
            "frames" => {
                let id = if !message.env_id.is_empty() {
                    message.env_id
                } else if !session.environment.is_empty() {
                    session.environment.clone()
                } else {
                    message
                        .frames
                        .first()
                        .map(|frame| frame.env_id.clone())
                        .unwrap_or_default()
                };
                if !session.environment.is_empty() && session.environment != id {
                    return Err(ingestion::Error::Environment.into());
                }
                for frame in &mut message.frames {
                    if frame.env_id.is_empty() {
                        frame.env_id = id.clone();
                    }
                }
                let save_id = id.clone();
                let token = session.focus_token();
                let (batch, grants) = self
                    .0
                    .owner
                    .call(move |ingestion| {
                        ingestion.process_frames_from(
                            &save_id,
                            &message.frames,
                            wall_time(),
                            token.as_deref(),
                        )
                    })
                    .await?;
                session.environment = id;
                if let Some((connection, _)) = &mut session.focus {
                    connection.grant(grants);
                }
                let up_to = self.publish_batch(batch);
                Ok((up_to > 0).then(|| IngesterMessage {
                    kind: "ack".into(),
                    up_to,
                    ..Default::default()
                }))
            }
            "herdr_focus_presence" => {
                if let Some(token) = session.focus_token()
                    && !session.presence_received
                    && message.focus_presence.len() <= MAX_TARGETS
                {
                    session.presence_received = true;
                    let environment = session.environment.clone();
                    let grants = self
                        .0
                        .owner
                        .call(move |ingestion| {
                            ingestion.accept_focus_presence(
                                &environment,
                                &token,
                                message.focus_presence,
                                wall_time(),
                            )
                        })
                        .await?;
                    if let Some((connection, _)) = &mut session.focus {
                        connection.grant(grants);
                    }
                }
                Ok(None)
            }
            "herdr_focus_result" => {
                if let Some(result) = message.focus_result {
                    session.receive_result(result);
                }
                Ok(None)
            }
            _ => Ok(None),
        }
    }
}

async fn dispatch(
    connection: &mut Option<(focus::Connection, mpsc::Receiver<focus::Dispatch>)>,
) -> Option<focus::Dispatch> {
    match connection {
        Some((_, incoming)) => incoming.recv().await,
        None => std::future::pending().await,
    }
}

async fn pending_closed(pending: &mut Option<focus::Dispatch>) {
    if let Some(dispatch) = pending {
        dispatch.result.closed().await;
    }
}

async fn expires(expiry: Option<i64>) {
    match expiry {
        Some(expiry) => {
            tokio::time::sleep(std::time::Duration::from_millis(
                expiry.saturating_sub(wall_time()).max(0) as u64,
            ))
            .await
        }
        None => std::future::pending().await,
    }
}

fn decode(text: &str) -> Result<ObserverMessage, serde_json::Error> {
    if text.len() > MAX_MESSAGE_BYTES {
        #[derive(Deserialize)]
        struct Envelope<'a> {
            #[serde(rename = "type", borrow)]
            kind: std::borrow::Cow<'a, str>,
        }
        let envelope = serde_json::from_str::<Envelope<'_>>(text)?;
        if envelope.kind.starts_with("herdr_focus_") {
            return Err(serde::de::Error::custom("focus payload exceeds size limit"));
        }
    }
    serde_json::from_str(text)
}

/// The last sequence of frames that could not be decoded. Values are skipped without a depth limit,
/// so this works for data that is nested too deeply.
fn last_sequence(text: &str) -> i64 {
    #[derive(Deserialize)]
    struct Frame {
        #[serde(default)]
        seq: i64,
    }
    #[derive(Deserialize)]
    struct Frames {
        #[serde(default)]
        frames: Vec<Frame>,
    }
    serde_json::from_str::<Frames>(text)
        .ok()
        .and_then(|message| message.frames.last().map(|frame| frame.seq.max(0)))
        .unwrap_or(0)
}

fn is_retryable(error: &owner::Error) -> bool {
    match error {
        owner::Error::Ingestion(error) => error.is_retryable(),
        owner::Error::Closed | owner::Error::Panicked | owner::Error::Join(_) => true,
    }
}

fn failure(error: &owner::Error) -> IngesterMessage {
    let (code, message) = match error {
        owner::Error::Ingestion(ingestion::Error::Version) => {
            ("unsupported_version", "frame version must be 1.0")
        }
        owner::Error::Ingestion(ingestion::Error::Environment) => (
            "environment",
            "telemetry environment does not match this observer connection",
        ),
        owner::Error::Ingestion(ingestion::Error::Identity) => {
            ("identity", "invalid telemetry agent identity")
        }
        owner::Error::Ingestion(ingestion::Error::Retention) => (
            "retention",
            "importing stored sessions needs an ingester in archival mode",
        ),
        owner::Error::Ingestion(ingestion::Error::Unsourced) => (
            "unsourced",
            "the machine that ran this session must import it first",
        ),
        owner::Error::Ingestion(ingestion::Error::Sequence) => {
            ("sequence", "telemetry sequence must be positive")
        }
        _ => {
            tracing::error!(%error,"telemetry batch was not committed");
            (
                "storage",
                "telemetry batch was not committed; retry without advancing its cursor",
            )
        }
    };
    IngesterMessage {
        kind: "error".into(),
        code: code.into(),
        message: message.into(),
        ..Default::default()
    }
}
