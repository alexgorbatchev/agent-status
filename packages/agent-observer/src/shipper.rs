//! Bounded, acknowledged telemetry delivery. Transcripts remain the durable queue.
use crate::focus;
use agent_common::{
    focus::MAX_MESSAGE_BYTES,
    local_focus::LocalFocus,
    types::{EnvironmentInfo, IngesterMessage, ObserverMessage, Retention, TelemetryFrame},
};
use agent_watcher::Acknowledgement;
use backoff::{ExponentialBackoff, ExponentialBackoffBuilder, backoff::Backoff};
use futures_util::{SinkExt, StreamExt};
use std::{
    collections::BTreeMap,
    io,
    ops::Bound::{Excluded, Unbounded},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{
    net::TcpStream,
    sync::{Notify, OwnedSemaphorePermit, Semaphore, oneshot, watch},
    time::{Instant, interval_at, sleep},
};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async,
    tungstenite::{self, Message, Utf8Bytes, client::IntoClientRequest, http::HeaderMap},
};
use tokio_util::sync::CancellationToken;
use url::Url;

/// Unacknowledged history in MiB. Live events wait only for the history sent before them, and a
/// batch costs a quarter at least, so that is a few batches.
const HISTORY_CAPACITY: u32 = 16;
const MIN_BATCH_COST: u32 = HISTORY_CAPACITY / 4;

/// Whether the ingester accepts history that observation would delete again.
#[derive(Clone, Debug, PartialEq)]
pub enum Archive {
    /// Not connected yet.
    Unknown,
    /// It expires history, or it is too old to import any.
    Refused,
    /// It keeps history in the database with this ID.
    Open(String),
}

fn header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|value| value.to_str().ok())
}

impl Archive {
    fn from_headers(headers: &HeaderMap) -> Self {
        let value = |name| header(headers, name);
        match (
            value(Retention::HEADER).map(str::parse),
            value(Retention::DATABASE_HEADER),
        ) {
            (Some(Ok(Retention::Archival)), Some(database)) => Self::Open(database.into()),
            _ => Self::Refused,
        }
    }
}

#[derive(Clone)]
pub struct Config {
    pub ingester_url: Url,
    pub bearer_token: String,
    pub environment: EnvironmentInfo,
    pub buffer_size: usize,
    pub heartbeat_interval: Duration,
    pub initial_backoff: Duration,
    pub max_backoff: Duration,
    pub sustained_health: Duration,
    pub backoff_randomization: f64,
}

impl Config {
    pub fn new(ingester_url: Url, environment: EnvironmentInfo) -> Self {
        Self {
            ingester_url,
            environment,
            bearer_token: String::new(),
            buffer_size: 100,
            heartbeat_interval: Duration::from_secs(10),
            initial_backoff: Duration::from_millis(500),
            max_backoff: Duration::from_secs(30),
            sustained_health: Duration::from_secs(5),
            backoff_randomization: 0.5,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("shipper stopped")]
    Stopped,
    #[error("telemetry delivery cancelled")]
    Cancelled,
    #[error("shipper is already running")]
    AlreadyRunning,
    #[error("invalid shipper configuration: {0}")]
    Configuration(&'static str),
    #[error("invalid WebSocket request")]
    Request(#[source] tungstenite::http::header::InvalidHeaderValue),
    #[error("WebSocket transport failed")]
    Transport(#[source] Box<tungstenite::Error>),
    #[error("telemetry serialization failed")]
    Serialization(#[from] serde_json::Error),
    #[error("ingester acknowledgement exceeds transmitted sequence")]
    InvalidAcknowledgement,
    #[error("saving acknowledged transcript checkpoint failed")]
    Checkpoint(#[source] io::Error),
    #[error("ingester no longer accepts this import")]
    ArchiveChanged,
    #[error("telemetry sequence exhausted")]
    SequenceExhausted,
}

impl From<tungstenite::Error> for Error {
    fn from(error: tungstenite::Error) -> Self {
        Self::Transport(Box::new(error))
    }
}

struct Pending {
    /// Shared with the socket: one tool result can take tens of megabytes.
    payload: Utf8Bytes,
    acknowledgement: Option<Acknowledgement>,
    /// Set for history. Reports whether the ingester stored the batch.
    stored: Option<oneshot::Sender<bool>>,
    _permit: OwnedSemaphorePermit,
}

#[derive(Default)]
struct State {
    last_sequence: i64,
    last_acknowledged: i64,
    /// Over all connections: the ingester can acknowledge what an earlier one delivered.
    last_sent: i64,
    /// The database behind the last connection, if the ingester named it.
    database: Option<String>,
    pending: BTreeMap<i64, Pending>,
}

pub struct Shipper {
    config: Config,
    local_focus: Option<LocalFocus>,
    state: Mutex<State>,
    capacity: Arc<Semaphore>,
    history: Arc<Semaphore>,
    archive: watch::Sender<Archive>,
    incoming: Notify,
    stop: CancellationToken,
    running: AtomicBool,
}

impl Shipper {
    pub fn new(mut config: Config) -> Result<Self, Error> {
        if !matches!(config.ingester_url.scheme(), "ws" | "wss") {
            return Err(Error::Configuration("URL must use ws or wss"));
        }
        if config.heartbeat_interval.is_zero()
            || config.initial_backoff.is_zero()
            || config.max_backoff < config.initial_backoff
        {
            return Err(Error::Configuration(
                "heartbeat and backoff intervals must be positive, with maximum at least initial",
            ));
        }
        if !(0.0..=1.0).contains(&config.backoff_randomization) {
            return Err(Error::Configuration(
                "backoff randomization must be between zero and one",
            ));
        }
        if config.buffer_size == 0 {
            config.buffer_size = 100;
        }
        if config.buffer_size > Semaphore::MAX_PERMITS {
            return Err(Error::Configuration(
                "buffer size exceeds native semaphore capacity",
            ));
        }
        Ok(Self {
            capacity: Arc::new(Semaphore::new(config.buffer_size)),
            history: Arc::new(Semaphore::new(HISTORY_CAPACITY as usize)),
            archive: watch::Sender::new(Archive::Unknown),
            config,
            local_focus: None,
            state: Mutex::new(State::default()),
            incoming: Notify::new(),
            stop: CancellationToken::new(),
            running: AtomicBool::new(false),
        })
    }

    pub(crate) fn with_local_focus(mut self, local_focus: LocalFocus) -> Self {
        self.local_focus = Some(local_focus);
        self
    }

    pub async fn enqueue(
        &self,
        cancel: &CancellationToken,
        mut frame: TelemetryFrame,
        acknowledgement: Option<Acknowledgement>,
    ) -> Result<i64, Error> {
        let permit = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(Error::Cancelled),
            _ = self.stop.cancelled() => return Err(Error::Stopped),
            permit = self.capacity.clone().acquire_owned() => permit.map_err(|_| Error::Stopped)?,
        };
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        frame.seq = state
            .last_sequence
            .checked_add(1)
            .ok_or(Error::SequenceExhausted)?;
        let seq = frame.seq;
        let message = ObserverMessage {
            kind: "frames".into(),
            frames: vec![frame],
            ..Default::default()
        };
        let payload = serde_json::to_string(&message)?.into();
        state.pending.insert(
            seq,
            Pending {
                payload,
                acknowledgement,
                stored: None,
                _permit: permit,
            },
        );
        state.last_sequence = seq;
        drop(state);
        self.incoming.notify_one();
        Ok(seq)
    }

    pub fn archive(&self) -> watch::Receiver<Archive> {
        self.archive.subscribe()
    }

    /// Queues one batch of a stored session for `database`. The result tells whether the ingester
    /// stored it, and closes when the ingester stops accepting this import.
    pub async fn enqueue_history(
        &self,
        cancel: &CancellationToken,
        database: &str,
        mut frames: Vec<TelemetryFrame>,
        bytes: usize,
    ) -> Result<oneshot::Receiver<bool>, Error> {
        let cost = u32::try_from(bytes >> 20)
            .unwrap_or(u32::MAX)
            .clamp(MIN_BATCH_COST, HISTORY_CAPACITY);
        let permit = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(Error::Cancelled),
            _ = self.stop.cancelled() => return Err(Error::Stopped),
            permit = self.history.clone().acquire_many_owned(cost) => permit.map_err(|_| Error::Stopped)?,
        };
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        // Checked under the lock that a change of archive also takes.
        if !matches!(&*self.archive.borrow(), Archive::Open(open) if open == database) {
            return Err(Error::ArchiveChanged);
        }
        let mut seq = state.last_sequence;
        for frame in &mut frames {
            seq = seq.checked_add(1).ok_or(Error::SequenceExhausted)?;
            frame.seq = seq;
        }
        let payload = serde_json::to_string(&ObserverMessage {
            kind: "frames".into(),
            frames,
            ..Default::default()
        })?
        .into();
        let (stored, result) = oneshot::channel();
        state.pending.insert(
            seq,
            Pending {
                payload,
                acknowledgement: None,
                stored: Some(stored),
                _permit: permit,
            },
        );
        state.last_sequence = seq;
        drop(state);
        self.incoming.notify_one();
        Ok(result)
    }

    /// Prepares for the database behind a new connection. Drops history meant for another one, or
    /// for one that would now delete it.
    fn connected(&self, headers: &HeaderMap) {
        let archive = Archive::from_headers(headers);
        let database = header(headers, Retention::DATABASE_HEADER).map(str::to_owned);
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.database != database {
            // Its cursor for this machine is from an earlier observer, which numbered other frames.
            // Reporting no acknowledged frame resets it.
            state.database = database;
            state.last_acknowledged = 0;
        }
        if *self.archive.borrow() != archive {
            state.pending.retain(|_, item| item.stored.is_none());
            self.archive.send_replace(archive);
        }
    }

    pub fn unacked_count(&self) -> usize {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pending
            .len()
    }

    pub fn stop(&self) {
        self.stop.cancel();
    }

    /// Runs until cancelled or stopped. The caller owns and joins this future.
    pub async fn run(&self, cancel: &CancellationToken) -> Result<(), Error> {
        if self.running.swap(true, Ordering::AcqRel) {
            return Err(Error::AlreadyRunning);
        }
        struct Running<'a>(&'a AtomicBool);
        impl Drop for Running<'_> {
            fn drop(&mut self) {
                self.0.store(false, Ordering::Release);
            }
        }
        let _running = Running(&self.running);
        let mut backoff = ExponentialBackoffBuilder::new()
            .with_initial_interval(self.config.initial_backoff)
            .with_max_interval(self.config.max_backoff)
            .with_multiplier(2.0)
            .with_randomization_factor(self.config.backoff_randomization)
            .with_max_elapsed_time(None)
            .build();
        let mut endpoint = self.config.ingester_url.clone();
        let _ = endpoint.set_username("");
        let _ = endpoint.set_password(None);
        endpoint.set_query(None);
        endpoint.set_fragment(None);
        loop {
            if cancel.is_cancelled() || self.stop.is_cancelled() {
                return Ok(());
            }
            tracing::info!(action = "ingester_connecting", ingester_url = %endpoint);
            match self.connect_and_stream(cancel, &mut backoff).await {
                Err(Error::Cancelled | Error::Stopped) => return Ok(()),
                Err(error @ Error::Checkpoint(_)) => return Err(error),
                Err(error) => {
                    tracing::warn!(action = "ingester_disconnected", ingester_url = %endpoint, error = %error)
                }
                Ok(()) => return Ok(()),
            }
            let delay = backoff.next_backoff().unwrap_or(self.config.max_backoff);
            tokio::select! {
                _ = cancel.cancelled() => return Ok(()),
                _ = self.stop.cancelled() => return Ok(()),
                _ = sleep(delay) => {},
            }
        }
    }

    async fn connect_and_stream(
        &self,
        cancel: &CancellationToken,
        backoff: &mut ExponentialBackoff,
    ) -> Result<(), Error> {
        let mut request = self.config.ingester_url.as_str().into_client_request()?;
        if !self.config.bearer_token.is_empty() {
            request.headers_mut().insert(
                "Authorization",
                format!("Bearer {}", self.config.bearer_token)
                    .parse()
                    .map_err(Error::Request)?,
            );
        }
        let (mut socket, response) = tokio::select! {
            _ = cancel.cancelled() => return Err(Error::Cancelled),
            _ = self.stop.cancelled() => return Err(Error::Stopped),
            result = connect_async(request) => result?,
        };
        self.connected(response.headers());
        self.send(cancel, &mut socket, self.hello(false)?).await?;
        tracing::info!(action = "ingester_connected");
        let mut heartbeat = interval_at(
            Instant::now() + self.config.heartbeat_interval,
            self.config.heartbeat_interval,
        );
        heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let healthy_at = sleep(self.config.sustained_health);
        tokio::pin!(healthy_at);
        let mut healthy = self.config.sustained_health.is_zero();
        if healthy {
            backoff.reset();
        }
        let mut sent_up_to = 0;
        let mut focus = focus::Connection::new(self.local_focus.as_ref(), cancel);
        loop {
            let next = {
                let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                let next = state
                    .pending
                    .range((Excluded(sent_up_to), Unbounded))
                    .next()
                    .map(|(&seq, item)| (seq, item.payload.clone()));
                if let Some((seq, _)) = &next {
                    state.last_sent = state.last_sent.max(*seq);
                }
                next
            };
            if let Some((seq, payload)) = next {
                self.send(cancel, &mut socket, payload).await?;
                sent_up_to = seq;
            }
            tokio::select! {
                biased;
                _ = cancel.cancelled() => return Err(Error::Cancelled),
                _ = self.stop.cancelled() => return Err(Error::Stopped),
                message = socket.next() => match message {
                    Some(Ok(Message::Text(text))) => {
                        if text.len() <= MAX_MESSAGE_BYTES
                            && let Ok(message) = serde_json::from_str::<IngesterMessage>(&text)
                        {
                            if message.kind == "ack" {
                                if message.up_to > self.state.lock().unwrap_or_else(|e| e.into_inner()).last_sent { return Err(Error::InvalidAcknowledgement); }
                                if !healthy { backoff.reset(); healthy = true; }
                                self.acknowledge(message.up_to)?;
                            } else if message.kind == "error" {
                                tracing::warn!(action = "ingester_refused", code = message.code, error = message.message);
                                self.reject(message.rejected);
                            } else if let Some(response) = focus.receive(message) {
                                self.send(cancel, &mut socket, serde_json::to_string(&response)?).await?;
                            }
                        }
                    },
                    Some(Ok(Message::Close(_))) | None => return Err(tungstenite::Error::ConnectionClosed.into()),
                    Some(Err(error)) => return Err(error.into()),
                    Some(Ok(_)) => {},
                },
                response = focus.next() => self.send(cancel, &mut socket, serde_json::to_string(&response)?).await?,
                _ = &mut healthy_at, if !healthy => { backoff.reset(); healthy = true; },
                _ = heartbeat.tick() => self.send(cancel, &mut socket, self.hello(true)?).await?,
                _ = self.incoming.notified() => {},
                _ = std::future::ready(()), if self.state.lock().unwrap_or_else(|e| e.into_inner()).pending.range((Excluded(sent_up_to), Unbounded)).next().is_some() => {},
            }
        }
    }

    fn hello(&self, heartbeat: bool) -> Result<String, Error> {
        let mut environment = self.config.environment.clone();
        if heartbeat {
            environment.last_heartbeat_at = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
                .try_into()
                .unwrap_or(i64::MAX);
        }
        let since = self
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .last_acknowledged;
        Ok(serde_json::to_string(&ObserverMessage {
            kind: "hello".into(),
            env_id: environment.id.clone(),
            environment: Some(environment),
            since,
            herdr_focus_v1: !heartbeat && self.local_focus.is_some(),
            ..Default::default()
        })?)
    }

    async fn send(
        &self,
        cancel: &CancellationToken,
        socket: &mut WebSocketStream<MaybeTlsStream<TcpStream>>,
        payload: impl Into<Utf8Bytes>,
    ) -> Result<(), Error> {
        tokio::select! {
            _ = cancel.cancelled() => Err(Error::Cancelled),
            _ = self.stop.cancelled() => Err(Error::Stopped),
            result = socket.send(Message::Text(payload.into())) => result.map_err(Into::into),
        }
    }

    /// Reports history that the ingester refuses, which a later acknowledgement would hide.
    fn reject(&self, last: i64) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(item) = state.pending.get_mut(&last)
            && let Some(stored) = item.stored.take()
        {
            let _ = stored.send(false);
            state.pending.remove(&last);
        }
    }

    fn acknowledge(&self, up_to: i64) -> Result<(), Error> {
        loop {
            let next = self
                .state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .pending
                .first_key_value()
                .filter(|(seq, _)| **seq <= up_to)
                .map(|(&seq, item)| (seq, item.acknowledgement.clone()));
            let Some((seq, acknowledgement)) = next else {
                break;
            };
            if let Some(acknowledgement) = acknowledgement {
                acknowledgement.acknowledge().map_err(Error::Checkpoint)?;
            }
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(stored) = state.pending.remove(&seq).and_then(|item| item.stored) {
                let _ = stored.send(true);
            }
            state.last_acknowledged = seq;
        }
        Ok(())
    }
}
