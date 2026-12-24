use crate::ingestion::{FocusGrant, FocusTarget};
use agent_common::focus::{self, Outcome, Request};
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
};
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

#[derive(Default)]
pub(super) struct Broker {
    sequence: AtomicU64,
    routes: Mutex<HashMap<String, Route>>,
}

struct Route {
    generation: u64,
    target: FocusTarget,
    token: String,
    process_started_at: Option<i64>,
    outgoing: mpsc::Sender<Dispatch>,
    revoked: CancellationToken,
}

pub(super) struct Dispatch {
    pub request: Request,
    pub result: oneshot::Sender<Outcome>,
}

pub(super) struct Connection {
    broker: Arc<Broker>,
    generation: u64,
    token: String,
    outgoing: mpsc::Sender<Dispatch>,
    revoked: CancellationToken,
    agents: VecDeque<String>,
}

impl Broker {
    fn sequence(&self) -> u64 {
        // Wrapping requires more than 2^64 actions or connections in one process.
        self.sequence.fetch_add(1, Ordering::Relaxed) + 1
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, Route>> {
        self.routes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn connect(
        self: &Arc<Self>,
        token: String,
        revoked: CancellationToken,
    ) -> (Connection, mpsc::Receiver<Dispatch>) {
        let (outgoing, incoming) = mpsc::channel(1);
        let connection = Connection {
            broker: self.clone(),
            generation: self.sequence(),
            token,
            outgoing,
            revoked,
            agents: VecDeque::new(),
        };
        (connection, incoming)
    }

    pub fn dispatch(
        &self,
        target: &FocusTarget,
        token: &str,
        expires_at: i64,
    ) -> Result<oneshot::Receiver<Outcome>, Outcome> {
        let routes = self.lock();
        let route = routes
            .get(&target.agent_id)
            .filter(|route| {
                !route.revoked.is_cancelled()
                    && route.token == token
                    && route.target.run_id == target.run_id
                    && route.target.environment == target.environment
                    && route.target.session == target.session
            })
            .ok_or(Outcome::Unavailable)?;
        let (result, incoming) = oneshot::channel();
        route
            .outgoing
            .try_send(Dispatch {
                request: Request {
                    sequence: self.sequence(),
                    run_id: target.run_id.clone(),
                    session: target.session.clone(),
                    expires_at,
                    process_started_at: route.process_started_at,
                },
                result,
            })
            .map_err(|error| match error {
                mpsc::error::TrySendError::Full(_) => Outcome::Busy,
                mpsc::error::TrySendError::Closed(_) => Outcome::Unavailable,
            })?;
        Ok(incoming)
    }
}

impl Connection {
    pub fn is_current(&self, environment: &str, request: &Request) -> bool {
        // A session copied from another environment keeps the ID that environment gave it.
        let routes = self.broker.lock();
        self.agents
            .iter()
            .filter_map(|id| routes.get(id))
            .any(|route| {
                route.generation == self.generation
                    && route.target.environment == environment
                    && route.target.run_id == request.run_id
                    && route.target.session == request.session
                    && !self.revoked.is_cancelled()
            })
    }

    pub fn grant(&mut self, grants: Vec<FocusGrant>) {
        let mut routes = self.broker.lock();
        for grant in grants {
            let target = grant.target;
            let existing = routes.get(&target.agent_id);
            // A newer connection keeps its route unless the session moved to this environment.
            if existing.is_some_and(|route| {
                route.generation > self.generation && route.target.environment == target.environment
            }) {
                continue;
            }
            let process_started_at = grant.process_started_at.or_else(|| {
                existing
                    .filter(|route| {
                        route.token == self.token
                            && route.target.run_id == target.run_id
                            && route.target.session == target.session
                    })
                    .and_then(|route| route.process_started_at)
            });
            if let Some(position) = self.agents.iter().position(|id| id == &target.agent_id) {
                self.agents.remove(position);
            } else if self.agents.len() == focus::MAX_TARGETS {
                let oldest = self.agents.pop_front().expect("full focus route list");
                remove_route(&mut routes, &oldest, self.generation);
            }
            self.agents.push_back(target.agent_id.clone());
            routes.insert(
                target.agent_id.clone(),
                Route {
                    generation: self.generation,
                    target,
                    token: self.token.clone(),
                    process_started_at,
                    outgoing: self.outgoing.clone(),
                    revoked: self.revoked.clone(),
                },
            );
        }
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        let mut routes = self.broker.lock();
        for id in &self.agents {
            remove_route(&mut routes, id, self.generation);
        }
    }
}

fn remove_route(routes: &mut HashMap<String, Route>, id: &str, generation: u64) {
    if routes
        .get(id)
        .is_some_and(|route| route.generation == generation)
    {
        routes.remove(id);
    }
}
