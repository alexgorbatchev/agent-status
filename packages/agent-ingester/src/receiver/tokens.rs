//! Per-machine ingest token management and the live connections each token authenticated.
use super::{http::json_error, *};
use crate::{
    ingestion::{self, Ingestion},
    owner,
};
use agent_status_store::{read, token_hash};
use axum::{
    Json,
    body::Bytes,
    extract::{Path, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard, PoisonError},
};

const PREFIX: &str = "ast_";
/// `ast_` followed by unpadded base64url of 32 bytes.
const SECRET_LEN: usize = PREFIX.len() + 43;

type Digest = [u8; 32];

#[derive(Default)]
struct TokenState {
    /// Active token digests mapped to their IDs; `None` until loaded from the database.
    active: Option<HashMap<Digest, String>>,
    /// Cancellation roots for open ingest connections, keyed by the token they authenticated with.
    sessions: HashMap<String, CancellationToken>,
}

/// In-memory token state. Every mutation (load, create, revoke, connection registration)
/// runs on the database owner thread, in the same order as the commits it mirrors, so:
/// - a connection authenticated before a revocation commit is registered before it is cancelled;
/// - the active set never admits a token after its revocation commits.
///
/// Handshakes read the set without the owner thread, so unknown secrets cost no database work.
#[derive(Default)]
pub(super) struct Registry(Mutex<TokenState>);
impl Registry {
    fn lock(&self) -> MutexGuard<'_, TokenState> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// `None` until loaded; otherwise whether `digest` belongs to an active token.
    fn known(&self, digest: &Digest) -> Option<bool> {
        self.lock()
            .active
            .as_ref()
            .map(|active| active.contains_key(digest))
    }
    /// Owner thread only.
    fn ensure_loaded(&self, ingestion: &Ingestion) -> ingestion::Result<()> {
        // Only the owner thread writes the set, so the query can run without holding the lock.
        if self.lock().active.is_none() {
            let active = read::active_ingest_token_digests(ingestion.connection())?;
            self.lock().active = Some(active.into_iter().collect());
        }
        Ok(())
    }
    /// Owner thread only, after the creation commits.
    fn created(&self, digest: Digest, id: &str) {
        if let Some(active) = &mut self.lock().active {
            active.insert(digest, id.to_owned());
        }
    }
    /// Owner thread only, after the revocation commits.
    fn revoked(&self, id: &str) {
        let mut state = self.lock();
        if let Some(active) = &mut state.active {
            active.retain(|_, active_id| active_id != id);
        }
        if let Some(cancel) = state.sessions.remove(id) {
            cancel.cancel();
        }
    }
    /// Owner thread only.
    fn register(&self, id: &str) -> CancellationToken {
        self.lock()
            .sessions
            .entry(id.to_owned())
            .or_default()
            .child_token()
    }
}

pub(super) struct Principal {
    pub id: String,
    pub revoked: CancellationToken,
}

impl Receiver {
    /// Loads active token digests so ingest handshakes can be filtered without the database.
    /// Handshakes load lazily when this has not run.
    pub async fn load_tokens(&self) -> Result<(), owner::Error> {
        let registry = self.0.tokens.clone();
        self.0
            .owner
            .call(move |ingestion| registry.ensure_loaded(ingestion))
            .await
    }

    /// Returns the identity and revocation signal of an active stored token.
    pub(super) async fn authenticate_stored(
        &self,
        headers: &HeaderMap,
    ) -> Result<Option<Principal>, owner::Error> {
        let Some(secret) = bearer(headers).filter(|secret| plausible(secret)) else {
            return Ok(None);
        };
        let digest = token_hash(secret);
        if self.0.tokens.known(&digest) == Some(false) {
            return Ok(None);
        }
        let secret = secret.to_owned();
        let registry = self.0.tokens.clone();
        self.0
            .owner
            .call(move |ingestion| {
                registry.ensure_loaded(ingestion)?;
                if registry.known(&digest) != Some(true) {
                    return Ok(None);
                }
                // The database stays authoritative for revocation and records the use.
                Ok(ingestion
                    .authenticate_token(&secret, wall_time())?
                    .map(|token| Principal {
                        revoked: registry.register(&token.id),
                        id: token.id,
                    }))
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

/// Token management always requires the operator token, even when it is configured empty.
pub(super) async fn authorize(
    State(receiver): State<Receiver>,
    request: Request,
    next: Next,
) -> Response {
    if receiver.0.token.is_empty() || !authorized(request.headers(), &receiver.0.token) {
        return json_error(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    next.run(request).await
}

/// Token responses can carry a one-time secret; no cache may retain them.
pub(super) async fn no_store(mut response: Response) -> Response {
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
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
    let registry = receiver.0.tokens.clone();
    match receiver
        .0
        .owner
        .call(move |ingestion| {
            let token = ingestion.create_token(&id, &label, &stored, wall_time())?;
            registry.created(token_hash(&stored), &token.id);
            Ok(token)
        })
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
    let registry = receiver.0.tokens.clone();
    match receiver
        .0
        .owner
        .call(move |ingestion| {
            let token = ingestion.revoke_token(&id, wall_time())?;
            registry.revoked(&id);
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
