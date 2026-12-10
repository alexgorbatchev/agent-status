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
