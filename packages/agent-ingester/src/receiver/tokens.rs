//! Per-machine ingest token management and the live connections each token authenticated.
use super::{http::json_error, *};
use crate::{ingestion, owner};
use agent_status_store::read;
use axum::{
    Json,
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::HashMap,
    sync::{Mutex, PoisonError},
};

const PREFIX: &str = "ast_";
/// `ast_` followed by unpadded base64url of 32 bytes.
const SECRET_LEN: usize = PREFIX.len() + 43;

/// Cancellation roots for open ingest connections, keyed by the stored token they authenticated with.
/// Registration and revocation both run on the database owner thread, so a connection
/// authenticated before a revocation commit is always registered before it is cancelled.
#[derive(Default)]
pub(super) struct Sessions(Mutex<HashMap<String, CancellationToken>>);
impl Sessions {
    fn register(&self, id: &str) -> CancellationToken {
        let mut sessions = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        sessions.entry(id.to_owned()).or_default().child_token()
    }
    fn revoke(&self, id: &str) {
        let removed = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(id);
        if let Some(cancel) = removed {
            cancel.cancel();
        }
    }
}

impl Receiver {
    /// Returns the revocation signal for a request bearing an active stored token, or `None`.
    pub(super) async fn authenticate_stored(
        &self,
        headers: &HeaderMap,
    ) -> Result<Option<CancellationToken>, owner::Error> {
        let Some(secret) = bearer(headers).filter(|secret| plausible(secret)) else {
            return Ok(None);
        };
        let secret = secret.to_owned();
        let sessions = self.0.sessions.clone();
        self.0
            .owner
            .call(move |ingestion| {
                Ok(ingestion
                    .authenticate_token(&secret, wall_time())?
                    .map(|token| sessions.register(&token.id)))
            })
            .await
    }
}

fn plausible(secret: &str) -> bool {
    secret.len() == SECRET_LEN
        && secret.starts_with(PREFIX)
        && secret[PREFIX.len()..]
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

fn random<const N: usize>() -> Result<[u8; N], getrandom::Error> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes)?;
    Ok(bytes)
}

pub(super) async fn list(State(receiver): State<Receiver>) -> Response {
    match receiver
        .0
        .owner
        .call(|ingestion| Ok(read::ingest_tokens(ingestion.connection())?))
        .await
    {
        Ok(tokens) => Json(json!({ "tokens": tokens })).into_response(),
        Err(error) => internal(&error),
    }
}

#[derive(Deserialize)]
struct Create {
    label: String,
}

pub(super) async fn create(State(receiver): State<Receiver>, body: Bytes) -> Response {
    let Ok(Create { label }) = serde_json::from_slice::<Create>(&body) else {
        return json_error(StatusCode::BAD_REQUEST, "invalid request body");
    };
    let label = label.trim().to_owned();
    if !(1..=64).contains(&label.chars().count()) {
        return json_error(StatusCode::BAD_REQUEST, "label must be 1-64 characters");
    }
    let (id, secret) = match (random::<8>(), random::<32>()) {
        (Ok(id), Ok(secret)) => (
            id.iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>(),
            format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(secret)),
        ),
        (Err(error), _) | (_, Err(error)) => {
            tracing::error!(%error, "generating ingest token failed");
            return json_error(StatusCode::INTERNAL_SERVER_ERROR, "generating token failed");
        }
    };
    let stored = secret.clone();
    match receiver
        .0
        .owner
        .call(move |ingestion| ingestion.create_token(&id, &label, &stored, wall_time()))
        .await
    {
        Ok(token) => (
            StatusCode::CREATED,
            Json(json!({ "token": token, "secret": secret })),
        )
            .into_response(),
        Err(error) => internal(&error),
    }
}

pub(super) async fn revoke(State(receiver): State<Receiver>, Path(id): Path<String>) -> Response {
    let sessions = receiver.0.sessions.clone();
    match receiver
        .0
        .owner
        .call(move |ingestion| {
            let token = ingestion.revoke_token(&id, wall_time())?;
            sessions.revoke(&id);
            Ok(token)
        })
        .await
    {
        Ok(token) => Json(token).into_response(),
        Err(owner::Error::Ingestion(ingestion::Error::Store(
            agent_status_store::Error::TokenNotFound,
        ))) => json_error(StatusCode::NOT_FOUND, "token not found"),
        Err(error) => internal(&error),
    }
}

fn internal(error: &owner::Error) -> Response {
    tracing::error!(%error, "ingest token operation failed");
    json_error(StatusCode::INTERNAL_SERVER_ERROR, &error.to_string())
}
