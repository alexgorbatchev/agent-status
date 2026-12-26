use crate::{
    backfill,
    config::Paths,
    git::Resolver,
    shipper::{self, Shipper},
};
use agent_common::{
    herdr::Client,
    local_focus::{LocalFocus, harness_type},
    types::{EnvironmentInfo, EventSource, TelemetryFrame},
};
use agent_watcher::{Config, Event, Handler};
use std::{io, sync::Arc};
use tokio_util::sync::CancellationToken;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("watching agent sessions failed")]
    Watcher(#[source] io::Error),
    #[error(transparent)]
    Shipper(#[from] shipper::Error),
}

pub async fn telemetry_frame(
    cancel: &CancellationToken,
    environment: &EnvironmentInfo,
    resolver: &Resolver,
    event: Event,
) -> io::Result<TelemetryFrame> {
    let (project, workspace) = resolver
        .resolve(cancel, &event.parsed.cwd, &event.parsed.git_branch)
        .await?;
    let mut data = event.parsed.data;
    agent_common::payload::sanitize_event_data(&mut data);
    Ok(TelemetryFrame {
        version: "1.0".into(),
        env_id: environment.id.clone(),
        environment: environment.clone(),
        agent_id: format!("{}:{}:{}", environment.id, event.harness, event.session_id),
        session_id: event.session_id,
        subagent_id: event.subagent_id,
        pid: i64::from(event.pid),
        harness: harness_type(event.harness),
        harness_version: event.harness_version,
        project,
        workspace,
        timestamp: event.parsed.timestamp,
        event_type: event.parsed.event_type,
        data,
        source: event.source.map(|source| EventSource {
            id: source.id,
            revision: source.revision,
            updated_at: source.updated_at,
        }),
        ..Default::default()
    })
}

/// Watches and ships until cancellation. Watcher workers join and persist checkpoints before
/// transport shutdown; unacknowledged transcript data stays available for restart replay.
pub async fn run(
    cancel: &CancellationToken,
    mut watcher: Config,
    shipper_config: shipper::Config,
    backfill: Option<backfill::Options>,
) -> Result<(), Error> {
    if cancel.is_cancelled() {
        return Ok(());
    }
    let paths = Paths::capture();
    if watcher.cursor_path.as_os_str().is_empty() {
        watcher.cursor_path = paths.observer_cache("observer-cursors.json");
    }
    if watcher.session_state_path.as_os_str().is_empty() {
        watcher.session_state_path = paths.observer_cache("observer-sessions.json");
    }
    let environment = Arc::new(shipper_config.environment.clone());
    let socket = LocalFocus::socket_path(dirs::home_dir(), |name| std::env::var(name).ok());
    let local = LocalFocus::new(watcher.clone(), Arc::new(Client::new(socket)));
    let shipper = Arc::new(Shipper::new(shipper_config)?.with_local_focus(local));
    let resolver = Arc::new(Resolver::default());
    let handler: Handler = Arc::new({
        let shipper = shipper.clone();
        let environment = environment.clone();
        move |cancel, event, acknowledgement| {
            let shipper = shipper.clone();
            let resolver = resolver.clone();
            let environment = environment.clone();
            Box::pin(async move {
                let frame = telemetry_frame(cancel, &environment, &resolver, event).await?;
                shipper
                    .enqueue(cancel, frame, acknowledgement)
                    .await
                    .map_err(io::Error::other)?;
                Ok(())
            })
        }
    });
    let watcher_cancel = cancel.child_token();
    let transport_cancel = CancellationToken::new();
    let importing = backfill.map(|options| {
        let (cancel, shipper) = (watcher_cancel.clone(), shipper.clone());
        tokio::spawn(async move { backfill::run(&cancel, shipper, environment, options).await })
    });
    let watching = agent_watcher::run(&watcher_cancel, watcher, handler);
    let shipping = shipper.run(&transport_cancel);
    tokio::pin!(watching, shipping);
    let result = tokio::select! {
        result = &mut watching => {
            shipper.stop();
            let shipped = shipping.await;
            result.map_err(Error::Watcher).and(shipped.map_err(Into::into))
        },
        result = &mut shipping => {
            watcher_cancel.cancel();
            let watched = watching.await;
            result.map_err(Into::into).and(watched.map_err(Error::Watcher))
        },
    };
    watcher_cancel.cancel();
    if let Some(importing) = importing
        && let Err(error) = importing.await
    {
        tracing::error!(action = "backfill_failed", %error);
    }
    result
}
