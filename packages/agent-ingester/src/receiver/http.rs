use super::*;
use crate::{
    ingestion::{self, FocusTarget, StateChange},
    owner,
};
use agent_common::focus::{Outcome, TIMEOUT_MS};
use agent_status_store::read;
use axum::{
    Json,
    body::Bytes,
    extract::{Path, Request, State},
    http::StatusCode,
    middleware::Next,
    response::{IntoResponse, Response},
};
use serde_json::json;

pub(super) async fn authorize(
    State(receiver): State<Receiver>,
    request: Request,
    next: Next,
) -> Response {
    if !receiver.0.token.is_empty() && !authorized(request.headers(), &receiver.0.token) {
        if request.uri().path().ends_with("/focus") {
            return json_error(StatusCode::UNAUTHORIZED, "unauthorized");
        }
        return (StatusCode::UNAUTHORIZED, "Unauthorized\n").into_response();
    }
    next.run(request).await
}
pub(super) async fn change(
    State(receiver): State<Receiver>,
    Path(id): Path<String>,
    body: Bytes,
) -> Response {
    let Ok(body) = serde_json::from_slice::<StateChange>(&body) else {
        return invalid_body();
    };
    match receiver
        .0
        .owner
        .call(move |ingestion| ingestion.change_state(&id, body, wall_time()))
        .await
    {
        Ok(agent) => {
            receiver.publish(ServerEvent {
                kind: "agent_upsert".into(),
                at: wall_time(),
                agent: Some(agent.clone()),
                ..Default::default()
            });
            Json(agent).into_response()
        }
        Err(error) => store_error(error),
    }
}
fn store_error(error: owner::Error) -> Response {
    let status = match &error {
        owner::Error::Ingestion(ingestion::Error::Store(agent_status_store::Error::NotFound)) => {
            StatusCode::NOT_FOUND
        }
        owner::Error::Ingestion(ingestion::Error::EmptyState) => StatusCode::BAD_REQUEST,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    };
    (status, format!("{error}\n")).into_response()
}
fn invalid_body() -> Response {
    (StatusCode::BAD_REQUEST, "invalid request body\n").into_response()
}
pub(super) fn json_error(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({"error":message}))).into_response()
}
pub(super) async fn focus(State(receiver): State<Receiver>, Path(id): Path<String>) -> Response {
    let expires_at = wall_time().saturating_add(TIMEOUT_MS);
    let deadline =
        tokio::time::Instant::now() + std::time::Duration::from_millis(TIMEOUT_MS as u64);
    let action = focus_agent(&receiver, id, expires_at, deadline);
    let outcome = match tokio::time::timeout_at(deadline, action).await {
        Ok(Ok(outcome)) => outcome,
        Ok(Err((status, message))) => return json_error(status, message),
        Err(_) => Outcome::TimedOut,
    };
    match outcome {
        Outcome::Focused {
            pane_id,
            workspace_id,
            tab_id,
        } if !pane_id.is_empty()
            && [&pane_id, &workspace_id, &tab_id]
                .iter()
                .all(|id| id.len() <= 256) =>
        {
            Json(json!({"ok":true,"paneId":pane_id,"workspaceId":workspace_id,"tabId":tab_id}))
                .into_response()
        }
        Outcome::NoTarget => json_error(
            StatusCode::NOT_FOUND,
            "no matching herdr pane found for agent",
        ),
        Outcome::Unavailable => json_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "terminal focus is unavailable on this environment",
        ),
        Outcome::Busy => json_error(StatusCode::SERVICE_UNAVAILABLE, "terminal focus is busy"),
        Outcome::TimedOut => json_error(
            StatusCode::GATEWAY_TIMEOUT,
            "terminal focus timed out; the outcome is unknown",
        ),
        Outcome::Unknown | Outcome::Focused { .. } => {
            json_error(StatusCode::BAD_GATEWAY, "terminal focus outcome is unknown")
        }
    }
}

async fn focus_agent(
    receiver: &Receiver,
    id: String,
    expires_at: i64,
    deadline: tokio::time::Instant,
) -> Result<Outcome, (StatusCode, &'static str)> {
    let broker = receiver.0.focus.clone();
    let local = receiver.0.local_environment.clone();
    let (target, result) = match receiver
        .0
        .owner
        .call(move |ingestion| {
            let db = ingestion.connection();
            let agent = read::agent(db, &id, wall_time())?;
            let target = FocusTarget::from_agent(&agent);
            let result = match &target {
                Some(target) if local.as_ref() == Some(&target.environment) => None,
                Some(target) => Some(match read::focus_token(db, &id)? {
                    Some(token) if wall_time() < expires_at => broker
                        .dispatch(target, &token, expires_at)
                        .map(|incoming| (token, incoming)),
                    _ => Err(Outcome::Unavailable),
                }),
                None => None,
            };
            Ok((target, result))
        })
        .await
    {
        Ok(value) => value,
        Err(owner::Error::Ingestion(ingestion::Error::Store(
            agent_status_store::Error::NotFound,
        ))) => return Err((StatusCode::NOT_FOUND, "agent not found")),
        Err(error) => {
            tracing::error!(%error, "focus target lookup failed");
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                "terminal focus lookup failed",
            ));
        }
    };
    let Some(target) = target else {
        return Err((StatusCode::CONFLICT, "agent is exited"));
    };
    match result {
        Some(Ok((token, incoming))) => {
            let outcome = incoming.await.unwrap_or(Outcome::Unknown);
            if !matches!(outcome, Outcome::Focused { .. }) {
                return Ok(outcome);
            }
            // A run rollover or credential revocation can race the round trip.
            let current = receiver
                .0
                .owner
                .call(move |ingestion| {
                    let db = ingestion.connection();
                    let agent = read::agent(db, &target.agent_id, wall_time())?;
                    Ok(
                        read::focus_token(db, &target.agent_id)?.as_ref() == Some(&token)
                            && FocusTarget::from_agent(&agent).is_some_and(|current| {
                                current.run_id == target.run_id
                                    && current.environment == target.environment
                                    && current.session == target.session
                            }),
                    )
                })
                .await
                .unwrap_or(false);
            Ok(if current { outcome } else { Outcome::Unknown })
        }
        Some(Err(outcome)) => Ok(outcome),
        None => {
            let cancel = receiver.0.cancel.child_token();
            let _guard = cancel.clone().drop_guard();
            Ok(receiver
                .0
                .local
                .focus(&cancel, &target.session, None, true, deadline)
                .await)
        }
    }
}
