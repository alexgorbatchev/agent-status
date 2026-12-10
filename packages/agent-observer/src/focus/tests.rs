use super::*;
use agent_common::{focus::Session, herdr::Client, types::HarnessType};
use std::sync::Arc;

fn request(sequence: u64, expires_at: i64) -> IngesterMessage {
    IngesterMessage {
        kind: "herdr_focus_request".into(),
        focus_request: Some(Request {
            sequence,
            run_id: "current-run".into(),
            session: Session {
                harness: HarnessType::Pi,
                session_id: "fixture".into(),
                pid: 0,
            },
            expires_at,
            process_started_at: None,
        }),
        ..Default::default()
    }
}

#[tokio::test]
async fn focus_requests_require_negotiation_and_cannot_replay_or_overlap() {
    let fixture = tempfile::tempdir().unwrap();
    let config = agent_watcher::Config {
        harnesses: vec![agent_watcher::Harness::Pi],
        pi_sessions_dir: fixture.path().to_owned(),
        ..Default::default()
    };
    let local = LocalFocus::new(config, Arc::new(Client::new(fixture.path().join("absent"))));
    let cancel = CancellationToken::new();
    let mut connection = Connection::new(Some(&local), &cancel);
    let expires = || wall_time() + TIMEOUT_MS;

    assert!(connection.receive(request(1, expires())).is_none());
    assert!(connection.work.is_empty());
    assert!(
        connection
            .receive(IngesterMessage {
                kind: "herdr_focus_ready".into(),
                herdr_focus_v1: true,
                ..Default::default()
            })
            .is_none()
    );
    let presence = tokio::time::timeout(Duration::from_secs(3), connection.next())
        .await
        .unwrap();
    assert_eq!(presence.kind, "herdr_focus_presence");
    assert!(presence.focus_presence.is_empty());

    assert!(connection.receive(request(1, wall_time() - 1)).is_none());
    assert!(connection.receive(request(1, expires())).is_none());
    let busy = connection
        .receive(request(2, expires()))
        .unwrap()
        .focus_result
        .unwrap();
    assert_eq!((busy.sequence, busy.outcome), (2, Outcome::Busy));
    let expired = connection.next().await.focus_result.unwrap();
    assert_eq!((expired.sequence, expired.outcome), (1, Outcome::TimedOut));
    assert!(connection.receive(request(2, expires())).is_none());
    assert!(connection.work.is_empty());

    assert!(connection.receive(request(3, expires())).is_none());
    let invalid = connection.next().await.focus_result.unwrap();
    assert_eq!(invalid.run_id, "current-run");
    assert_eq!((invalid.sequence, invalid.outcome), (3, Outcome::NoTarget));
}

#[tokio::test]
async fn terminal_focus_accepts_bounded_clock_skew_and_rejects_excessive_future_expiry() {
    let fixture = tempfile::tempdir().unwrap();
    let local = LocalFocus::new(
        agent_watcher::Config::default(),
        Arc::new(Client::new(fixture.path().join("absent"))),
    );
    let cancel = CancellationToken::new();
    let mut connection = Connection::new(Some(&local), &cancel);
    connection.ready = true;

    assert!(
        connection
            .receive(request(1, wall_time() + TIMEOUT_MS + 500))
            .is_none()
    );
    let skewed = connection.next().await.focus_result.unwrap();
    assert_eq!((skewed.sequence, skewed.outcome), (1, Outcome::NoTarget));

    assert!(
        connection
            .receive(request(2, wall_time() + TIMEOUT_MS + 5_000))
            .is_none()
    );
    let future = connection.next().await.focus_result.unwrap();
    assert_eq!((future.sequence, future.outcome), (2, Outcome::TimedOut));

    let central_now = 10_000;
    let expiry = central_now + TIMEOUT_MS;
    assert_eq!(
        focus_budget(expiry, central_now - 1_000),
        Some(Duration::from_millis(3_500))
    );
    assert_eq!(
        focus_budget(expiry, central_now + 1_000),
        Some(Duration::from_millis(2_500))
    );
    assert_eq!(focus_budget(expiry, central_now - 1_001), None);
    assert_eq!(focus_budget(expiry, expiry), None);
}

#[tokio::test]
async fn local_focus_stops_at_its_monotonic_deadline() {
    let fixture = tempfile::tempdir().unwrap();
    let (started, mut scan_started) = tokio::sync::mpsc::channel(1);
    let config = agent_watcher::Config {
        harnesses: vec![agent_watcher::Harness::Pi],
        pi_sessions_dir: fixture.path().to_owned(),
        process_snapshot_provider: Arc::new(move |cancel: &CancellationToken| {
            let _ = started.try_send(());
            while !cancel.is_cancelled() {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(std::io::Error::other("cancelled fixture scan"))
        }),
        ..Default::default()
    };
    let local = LocalFocus::new(config, Arc::new(Client::new(fixture.path().join("absent"))));
    let cancel = CancellationToken::new();
    let mut connection = Connection::new(Some(&local), &cancel);
    connection.ready = true;
    let now = tokio::time::Instant::now();
    let mut pending = request(1, wall_time() + 300);
    pending.focus_request.as_mut().unwrap().session.pid = 42;
    assert!(connection.receive(pending).is_none());
    let expired = tokio::time::timeout(Duration::from_secs(2), connection.next())
        .await
        .unwrap()
        .focus_result
        .unwrap();
    assert_eq!((expired.sequence, expired.outcome), (1, Outcome::TimedOut));
    assert_eq!(scan_started.try_recv(), Ok(()));
    assert!(now.elapsed() >= Duration::from_millis(290));
}
