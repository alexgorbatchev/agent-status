//! Imports the sessions already stored on this machine into an ingester that keeps an archive.
use crate::{
    git::Resolver,
    shipper::{self, Archive, Shipper},
};
use agent_common::types::{
    EnvironmentInfo, EventSource, HarnessType, ProjectInfo, TelemetryFrame, WorkspaceInfo,
};
use agent_parser::{DiscoverOptions, Discovery, Harness, SessionSource};
use agent_watcher::archive::{self, StoredEvent};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs,
    io::{self, BufRead, BufReader, BufWriter, Seek, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::{
    runtime::Handle,
    sync::{mpsc, oneshot},
};
use tokio_util::sync::CancellationToken;

/// One batch is one ingester transaction, during which live events wait.
const BATCH_FRAMES: usize = 100;
const BATCH_BYTES: usize = 4 * 1024 * 1024;
/// The ingester refuses messages above 64 MiB, which leaves room for the rest of the message.
const MAX_FRAME_BYTES: usize = 64 * 1024 * 1024 - 1024;
const SAVE_INTERVAL: Duration = Duration::from_secs(2);
const REPORT_INTERVAL: Duration = Duration::from_secs(30);

pub type Discover = Arc<dyn Fn(&dyn Fn() -> bool) -> Discovery + Send + Sync>;

#[derive(Clone)]
pub struct Options {
    /// Finds stored sessions until the given function reports cancellation.
    pub discover: Discover,
    pub progress_path: PathBuf,
}

impl Options {
    /// Imports from the standard storage locations of every supported agent.
    pub fn new(progress_path: PathBuf) -> Self {
        Self {
            discover: Arc::new(|is_cancelled| {
                archive::discover(&DiscoverOptions::default(), is_cancelled)
            }),
            progress_path,
        }
    }
}

/// The sessions one database already has, by the time each last changed.
#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
struct Progress {
    database: String,
    sessions: HashMap<String, i64>,
}

impl Progress {
    /// Missing or unreadable progress only costs time: the ingester recognizes what it has.
    fn load(path: &Path, database: &str) -> Self {
        fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Self>(&bytes).ok())
            .filter(|progress| progress.database == database)
            .unwrap_or_else(|| Self {
                database: database.into(),
                ..Default::default()
            })
    }

    fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let temporary = path.with_extension("tmp");
        fs::write(&temporary, serde_json::to_vec(self)?)?;
        fs::rename(temporary, path)
    }
}

/// Storage can hold two copies of a session, so the path is part of its key.
fn key(source: &SessionSource) -> String {
    let mut digest = Sha256::new();
    for part in [
        HarnessType::from(source.harness).as_str().as_bytes(),
        source.session_id.as_bytes(),
        source.path.as_os_str().as_encoded_bytes(),
    ] {
        digest.update(part);
        digest.update([0]);
    }
    base16ct::lower::encode_string(&digest.finalize())
}

/// Imports while the ingester keeps an archive, and starts again for another database.
pub async fn run(
    cancel: &CancellationToken,
    shipper: Arc<Shipper>,
    environment: Arc<EnvironmentInfo>,
    options: Options,
) {
    let mut archive = shipper.archive();
    loop {
        let current = archive.borrow_and_update().clone();
        let stop = cancel.child_token();
        let importing = match current {
            Archive::Unknown => None,
            Archive::Refused => {
                tracing::error!(
                    action = "backfill_refused",
                    error = "importing stored sessions needs an ingester with --retention-mode archival"
                );
                None
            }
            Archive::Open(database) => Some(tokio::spawn(import(
                stop.clone(),
                shipper.clone(),
                environment.clone(),
                options.clone(),
                database,
            ))),
        };
        let is_done = tokio::select! {
            _ = cancel.cancelled() => true,
            changed = archive.changed() => changed.is_err(),
        };
        stop.cancel();
        if let Some(importing) = importing
            && let Err(error) = importing.await
        {
            tracing::error!(action = "backfill_failed", %error);
        }
        if is_done {
            return;
        }
    }
}

/// A session whose batches are all sent. It is imported once every batch is stored.
struct Sent {
    key: String,
    modified_at: i64,
    harness: HarnessType,
    session_id: String,
    is_read: bool,
    events: usize,
    batches: Vec<oneshot::Receiver<bool>>,
}

#[derive(Default)]
struct Counts {
    imported: usize,
    empty: usize,
    failed: usize,
    events: usize,
}

async fn import(
    cancel: CancellationToken,
    shipper: Arc<Shipper>,
    environment: Arc<EnvironmentInfo>,
    options: Options,
    database: String,
) {
    let mut progress = Progress::load(&options.progress_path, &database);
    let (sender, mut sent) = mpsc::channel(64);
    let reader = Reader {
        cancel: cancel.clone(),
        shipper,
        environment,
        // Sessions of one project are spread over the whole import.
        resolver: Resolver::new(Duration::from_secs(3600)),
        database,
        runtime: Handle::current(),
    };
    let done = progress.sessions.clone();
    let discover = options.discover.clone();
    let reading = tokio::task::spawn_blocking(move || reader.run(&discover, &done, &sender));

    let mut counts = Counts::default();
    let mut saved_at = Instant::now();
    let mut reported_at = Instant::now();
    'sessions: while let Some(session) = sent.recv().await {
        let mut is_stored = true;
        for batch in session.batches {
            let stored = tokio::select! {
                _ = cancel.cancelled() => break 'sessions,
                stored = batch => stored,
            };
            // The sender is dropped when the ingester no longer accepts this import.
            let Ok(stored) = stored else { break 'sessions };
            is_stored &= stored;
        }
        if !session.is_read || !is_stored {
            counts.failed += 1;
            tracing::warn!(
                action = "backfill_session_failed",
                harness = session.harness.as_str(),
                session_id = session.session_id,
                reason = if session.is_read {
                    "the ingester refused some of it"
                } else {
                    "it could not be read"
                }
            );
        } else {
            progress.sessions.insert(session.key, session.modified_at);
            counts.events += session.events;
            if session.events == 0 {
                counts.empty += 1;
            } else {
                counts.imported += 1;
            }
        }
        if saved_at.elapsed() >= SAVE_INTERVAL {
            save(&progress, &options.progress_path);
            saved_at = Instant::now();
        }
        if reported_at.elapsed() >= REPORT_INTERVAL {
            report("backfill_progress", &counts);
            reported_at = Instant::now();
        }
    }
    drop(sent);
    save(&progress, &options.progress_path);
    match reading.await {
        Ok(Read {
            is_complete: true,
            skipped,
            unreadable,
            oversized,
        }) => {
            tracing::info!(
                action = "backfill_read",
                skipped,
                unreadable_records = unreadable,
                oversized_records = oversized
            );
            report("backfill_finished", &counts);
        }
        Ok(_) => report("backfill_stopped", &counts),
        Err(error) => tracing::error!(action = "backfill_failed", %error),
    }
}

fn report(action: &str, counts: &Counts) {
    tracing::info!(
        action,
        imported = counts.imported,
        empty = counts.empty,
        failed = counts.failed,
        events = counts.events
    );
}

fn save(progress: &Progress, path: &Path) {
    if let Err(error) = progress.save(path) {
        tracing::warn!(action = "backfill_progress_not_saved", %error);
    }
}

struct Read {
    is_complete: bool,
    skipped: usize,
    unreadable: usize,
    oversized: usize,
}

/// Reads sessions one at a time on a blocking thread. Sending waits for the ingester, so memory
/// holds the current record and a few batches.
struct Reader {
    cancel: CancellationToken,
    shipper: Arc<Shipper>,
    environment: Arc<EnvironmentInfo>,
    resolver: Resolver,
    database: String,
    runtime: Handle,
}

impl Reader {
    fn run(
        &self,
        discover: &Discover,
        done: &HashMap<String, i64>,
        sent: &mpsc::Sender<Sent>,
    ) -> Read {
        let mut read = Read {
            is_complete: false,
            skipped: 0,
            unreadable: 0,
            oversized: 0,
        };
        let mut found = discover(&|| self.cancel.is_cancelled());
        // A subagent inside a session adds to it, so the session comes first.
        found.sources.sort_by_key(|source| {
            let (session, subagent) = archive::identity(source);
            subagent.is_some_and(|subagent| subagent != session)
        });
        tracing::info!(
            action = "backfill_started",
            sessions = found.sources.len(),
            unreadable_locations = found.errors.len()
        );
        for source in &found.sources {
            if self.cancel.is_cancelled() {
                return read;
            }
            let key = key(source);
            if done.get(&key) == Some(&source.modified_at) {
                read.skipped += 1;
                continue;
            }
            let mut session = match Session::new(self, source) {
                Ok(session) => session,
                Err(error) => {
                    tracing::error!(action = "backfill_failed", %error);
                    return read;
                }
            };
            let result = archive::read(
                source,
                now(),
                |event| session.add(event),
                |_| read.unreadable += 1,
            );
            let spooled = session.send_spooled();
            session.flush();
            read.oversized += session.oversized;
            if session.is_stopped
                || sent
                    .blocking_send(Sent {
                        key,
                        modified_at: source.modified_at,
                        harness: source.harness.into(),
                        session_id: session.session_id,
                        is_read: result.is_ok() && spooled.is_ok(),
                        events: session.events,
                        batches: session.batches,
                    })
                    .is_err()
            {
                return read;
            }
        }
        read.is_complete = !self.cancel.is_cancelled();
        read
    }
}

struct Session<'a> {
    reader: &'a Reader,
    source: &'a SessionSource,
    session_id: String,
    subagent_id: Option<String>,
    header: Option<StoredEvent>,
    place: Option<(ProjectInfo, WorkspaceInfo)>,
    /// Holds a session from a database that its application is using. Waiting for the ingester
    /// while reading it would keep a transaction open, and the database's log could not shrink.
    spool: Option<BufWriter<fs::File>>,
    spool_failed: bool,
    pending: Vec<TelemetryFrame>,
    pending_bytes: usize,
    batches: Vec<oneshot::Receiver<bool>>,
    events: usize,
    oversized: usize,
    is_stopped: bool,
}

impl<'a> Session<'a> {
    fn new(reader: &'a Reader, source: &'a SessionSource) -> io::Result<Self> {
        let (session_id, subagent_id) = archive::identity(source);
        let is_database = matches!(source.harness, Harness::T3Code | Harness::Grokbot);
        Ok(Self {
            reader,
            source,
            session_id,
            subagent_id,
            header: None,
            place: None,
            spool: is_database
                .then(tempfile::tempfile)
                .transpose()?
                .map(BufWriter::new),
            spool_failed: false,
            pending: Vec::new(),
            pending_bytes: 0,
            batches: Vec::new(),
            events: 0,
            oversized: 0,
            is_stopped: false,
        })
    }

    /// Returns whether to continue reading.
    fn add(&mut self, event: StoredEvent) -> bool {
        if self.reader.cancel.is_cancelled() {
            self.is_stopped = true;
        }
        if self.is_stopped {
            return false;
        }
        if event.source.is_none() {
            // A session that never got any further is not worth storing.
            if self.events == 0 {
                self.header = Some(event);
            }
            return true;
        }
        if let Some(mut header) = self.header.take() {
            header.parsed.timestamp = event.parsed.timestamp;
            self.push(header);
        }
        self.events += 1;
        self.push(event);
        !self.is_stopped
    }

    fn push(&mut self, event: StoredEvent) {
        let frame = self.frame(event);
        match &mut self.spool {
            Some(spool) => {
                if serde_json::to_writer(&mut *spool, &frame).is_err()
                    || spool.write_all(b"\n").is_err()
                {
                    self.spool_failed = true;
                }
            }
            None => self.queue(frame),
        }
    }

    fn send_spooled(&mut self) -> io::Result<()> {
        let Some(spool) = self.spool.take() else {
            return Ok(());
        };
        if self.spool_failed {
            return Err(io::Error::other("spooling a session failed"));
        }
        let mut file = spool.into_inner().map_err(|error| error.into_error())?;
        file.rewind()?;
        let mut reader = BufReader::new(file);
        let mut line = Vec::new();
        while !self.is_stopped && reader.read_until(b'\n', &mut line)? > 0 {
            self.queue(serde_json::from_slice(&line)?);
            line.clear();
        }
        Ok(())
    }

    fn queue(&mut self, frame: TelemetryFrame) {
        let bytes = serialized_length(&frame);
        if bytes > MAX_FRAME_BYTES {
            self.oversized += 1;
            return;
        }
        if self.pending.len() >= BATCH_FRAMES || self.pending_bytes + bytes > BATCH_BYTES {
            self.flush();
        }
        self.pending.push(frame);
        self.pending_bytes += bytes;
    }

    fn flush(&mut self) {
        if self.pending.is_empty() || self.is_stopped {
            return;
        }
        let bytes = std::mem::take(&mut self.pending_bytes);
        let frames = std::mem::take(&mut self.pending);
        match self
            .reader
            .runtime
            .block_on(self.reader.shipper.enqueue_history(
                &self.reader.cancel,
                &self.reader.database,
                frames,
                bytes,
            )) {
            Ok(stored) => self.batches.push(stored),
            Err(shipper::Error::Serialization(_)) => self.oversized += 1,
            Err(_) => self.is_stopped = true,
        }
    }

    fn frame(&mut self, event: StoredEvent) -> TelemetryFrame {
        let StoredEvent { mut parsed, source } = event;
        agent_common::payload::sanitize_event_data(&mut parsed.data);
        let (project, workspace) = self.place(&parsed.cwd, &parsed.git_branch);
        let environment = &self.reader.environment;
        let harness = HarnessType::from(self.source.harness);
        TelemetryFrame {
            version: "1.0".into(),
            env_id: environment.id.clone(),
            environment: (**environment).clone(),
            agent_id: format!(
                "{}:{}:{}",
                environment.id,
                harness.as_str(),
                self.session_id
            ),
            session_id: self.session_id.clone(),
            subagent_id: self.subagent_id.clone(),
            harness,
            project,
            workspace,
            timestamp: parsed.timestamp,
            event_type: parsed.event_type,
            data: parsed.data,
            source: source.map(|source| EventSource {
                id: source.id,
                revision: source.revision,
                updated_at: source.updated_at,
            }),
            is_historical: true,
            ..Default::default()
        }
    }

    /// Where the session ran. The directory may be gone, and its branch today says nothing about
    /// the branch then.
    fn place(&mut self, cwd: &str, branch: &str) -> (ProjectInfo, WorkspaceInfo) {
        if let Some(place) = &self.place {
            return place.clone();
        }
        let cwd = if cwd.is_empty() {
            &self.source.cwd
        } else {
            Path::new(cwd)
        };
        let resolved = cwd.is_absolute().then(|| {
            self.reader
                .runtime
                .block_on(self.reader.resolver.resolve(&self.reader.cancel, cwd, ""))
        });
        let (project, mut workspace) = match resolved {
            Some(Ok(place)) => place,
            // Resolving fails only when cancelled.
            Some(Err(_)) => {
                self.is_stopped = true;
                Default::default()
            }
            None => (
                ProjectInfo {
                    id: "unknown".into(),
                    name: "Unknown project".into(),
                    ..Default::default()
                },
                WorkspaceInfo::default(),
            ),
        };
        workspace.is_detached = false;
        workspace.branch = if branch.is_empty() {
            self.source.git_branch.clone()
        } else {
            branch.into()
        };
        self.place = Some((project.clone(), workspace.clone()));
        (project, workspace)
    }
}

fn serialized_length(frame: &TelemetryFrame) -> usize {
    struct Length(usize);
    impl io::Write for Length {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0 += bytes.len();
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut length = Length(0);
    match serde_json::to_writer(&mut length, frame) {
        Ok(()) => length.0,
        Err(_) => usize::MAX,
    }
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .try_into()
        .unwrap_or(i64::MAX)
}
