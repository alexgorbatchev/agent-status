use agent_common::{
    focus::{Outcome, Request, Result as FocusResult, TIMEOUT_MS},
    local_focus::LocalFocus,
    types::{IngesterMessage, ObserverMessage},
};
use futures_util::{StreamExt, stream::FuturesUnordered};
use std::{
    future::Future,
    pin::Pin,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio_util::sync::{CancellationToken, DropGuard};

#[cfg(test)]
mod tests;

type Work<'a> = Pin<Box<dyn Future<Output = ObserverMessage> + Send + 'a>>;
const MAX_CLOCK_SKEW_MS: i64 = 1_000;

pub(crate) struct Connection<'a> {
    local: Option<&'a LocalFocus>,
    cancel: CancellationToken,
    _cancel_on_drop: DropGuard,
    ready: bool,
    last_sequence: u64,
    focusing: bool,
    work: FuturesUnordered<Work<'a>>,
}

impl<'a> Connection<'a> {
    pub fn new(local: Option<&'a LocalFocus>, parent: &CancellationToken) -> Self {
        let cancel = parent.child_token();
        Self {
            local,
            _cancel_on_drop: cancel.clone().drop_guard(),
            cancel,
            ready: false,
            last_sequence: 0,
            focusing: false,
            work: FuturesUnordered::new(),
        }
    }

    pub fn receive(&mut self, message: IngesterMessage) -> Option<ObserverMessage> {
        let local = self.local?;
        match message.kind.as_str() {
            "herdr_focus_ready" if message.herdr_focus_v1 && !self.ready => {
                self.ready = true;
                let cancel = self.cancel.clone();
                self.work.push(Box::pin(async move {
                    let focus_presence =
                        tokio::time::timeout(Duration::from_secs(2), local.presence(&cancel))
                            .await
                            .unwrap_or_default();
                    ObserverMessage {
                        kind: "herdr_focus_presence".into(),
                        focus_presence,
                        ..Default::default()
                    }
                }));
                None
            }
            "herdr_focus_request" if self.ready => {
                let request = message.focus_request?;
                if request.sequence <= self.last_sequence {
                    return None;
                }
                self.last_sequence = request.sequence;
                if self.focusing {
                    return Some(response(request, Outcome::Busy));
                }
                self.focusing = true;
                let cancel = self.cancel.child_token();
                self.work.push(Box::pin(async move {
                    let _guard = cancel.clone().drop_guard();
                    let outcome = if request.run_id.is_empty() || request.run_id.len() > 256 {
                        Outcome::NoTarget
                    } else if let Some(budget) = focus_budget(request.expires_at, wall_time()) {
                        let deadline = tokio::time::Instant::now() + budget;
                        tokio::time::timeout_at(
                            deadline,
                            local.focus(
                                &cancel,
                                &request.session,
                                request.process_started_at,
                                false,
                                deadline,
                            ),
                        )
                        .await
                        .unwrap_or(Outcome::TimedOut)
                    } else {
                        Outcome::TimedOut
                    };
                    response(request, outcome)
                }));
                None
            }
            _ => None,
        }
    }

    pub async fn next(&mut self) -> ObserverMessage {
        match self.work.next().await {
            Some(response) => {
                if response.focus_result.is_some() {
                    self.focusing = false;
                }
                response
            }
            None => std::future::pending().await,
        }
    }
}

fn focus_budget(expires_at: i64, local_time: i64) -> Option<Duration> {
    let remaining = expires_at.saturating_sub(local_time);
    (1..=TIMEOUT_MS + MAX_CLOCK_SKEW_MS)
        .contains(&remaining)
        .then(|| Duration::from_millis(remaining.min(TIMEOUT_MS) as u64))
}

fn response(request: Request, outcome: Outcome) -> ObserverMessage {
    ObserverMessage {
        kind: "herdr_focus_result".into(),
        focus_result: Some(FocusResult {
            sequence: request.sequence,
            run_id: request.run_id,
            outcome,
        }),
        ..Default::default()
    }
}

fn wall_time() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .try_into()
        .unwrap_or(i64::MAX)
}
