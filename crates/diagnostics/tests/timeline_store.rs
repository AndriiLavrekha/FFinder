use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use ffinder_diagnostics::{
    DiagnosticEvent, DiagnosticEventKind, DiagnosticReason, DiagnosticRootId,
    DiagnosticRootIdError, DiagnosticSubject, HealthTimeline, HealthTimelineStore,
    MAX_HEALTH_EVENTS,
};

fn temp_path(name: &str) -> PathBuf {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system time is after the Unix epoch")
        .as_nanos();
    std::env::temp_dir().join(format!("ffinder-diagnostics-{name}-{unique}.ffdiag"))
}

fn root_id(value: &str) -> DiagnosticRootId {
    DiagnosticRootId::new(value).expect("test root identifier is safe")
}

#[test]
fn timeline_evicts_oldest_event_after_256_entries() {
    let mut timeline = HealthTimeline::new();
    for timestamp_ms in 0..=MAX_HEALTH_EVENTS as u64 {
        timeline.record(DiagnosticEvent::service_started(timestamp_ms));
    }

    assert_eq!(timeline.events().len(), MAX_HEALTH_EVENTS);
    assert_eq!(timeline.events()[0].timestamp_ms(), 1);
}

#[test]
fn restart_load_preserves_events_and_successful_root_timestamp() {
    let path = temp_path("timeline");
    let mut timeline = HealthTimeline::new();
    timeline.mark_reconcile_succeeded(root_id("docs"), 42);

    HealthTimelineStore::save_atomic(&path, &timeline).expect("timeline saves");
    let restored = HealthTimelineStore::load(&path).expect("timeline loads");

    assert_eq!(restored.events(), timeline.events());
    assert_eq!(
        restored.last_successful_reconcile_ms(&root_id("docs")),
        Some(42)
    );
    fs::remove_file(path).expect("test timeline is removed");
}

#[test]
fn missing_store_loads_an_empty_timeline() {
    let path = temp_path("missing");

    let timeline = HealthTimelineStore::load(&path).expect("missing store is empty");

    assert!(timeline.events().is_empty());
    assert_eq!(
        timeline.last_successful_reconcile_ms(&root_id("docs")),
        None
    );
}

#[test]
fn failed_reconciliation_does_not_update_authoritative_timestamp() {
    let mut timeline = HealthTimeline::new();
    timeline.mark_reconcile_succeeded(root_id("docs"), 42);
    timeline.record(DiagnosticEvent::reconciliation_failed(root_id("docs"), 43));

    assert_eq!(
        timeline.last_successful_reconcile_ms(&root_id("docs")),
        Some(42)
    );
}

#[test]
fn persisted_events_expose_only_fixed_safe_fields() {
    let event = DiagnosticEvent::watcher_failed(root_id("docs"), 7);

    assert_eq!(event.kind(), DiagnosticEventKind::WatcherFailed);
    assert_eq!(
        event.subject(),
        &DiagnosticSubject::FolderRoot(root_id("docs"))
    );
    assert_eq!(event.reason(), DiagnosticReason::WatcherUnavailable);
    assert_eq!(event.timestamp_ms(), 7);
}

#[test]
fn corrupt_store_is_rejected_without_partial_timeline() {
    let path = temp_path("corrupt");
    fs::write(&path, "FFINDER-HEALTH-TIMELINE\t1\nevent\tbad\n")
        .expect("corrupt test store writes");

    let error = HealthTimelineStore::load(&path).expect_err("malformed store is rejected");

    assert!(error.to_string().contains("invalid"));
    fs::remove_file(path).expect("test timeline is removed");
}

#[test]
fn atomic_save_replaces_existing_timeline() {
    let path = temp_path("replace");
    let mut first = HealthTimeline::new();
    first.record(DiagnosticEvent::service_started(1));
    HealthTimelineStore::save_atomic(&path, &first).expect("first timeline saves");

    let mut replacement = HealthTimeline::new();
    replacement.record(DiagnosticEvent::service_stopped(2));
    HealthTimelineStore::save_atomic(&path, &replacement).expect("replacement saves");

    let restored = HealthTimelineStore::load(&path).expect("replacement loads");
    assert_eq!(restored.events(), replacement.events());
    fs::remove_file(path).expect("test timeline is removed");
}

#[test]
fn diagnostic_root_id_rejects_prohibited_private_data() {
    for prohibited in [
        "",
        "C:\\private",
        "folder/name",
        "folder\\name",
        "folder name",
    ] {
        assert_eq!(
            DiagnosticRootId::new(prohibited),
            Err(DiagnosticRootIdError::InvalidRootId)
        );
    }
}

#[test]
fn store_rejects_invalid_event_kind_subject_reason_combination() {
    let path = temp_path("invalid-event-shape");
    fs::write(
        &path,
        "FFINDER-HEALTH-TIMELINE\t1\nevent\t7\twatcher_failed\tfolder_root\tdocs\tnone\n",
    )
    .expect("invalid-shape test store writes");

    assert!(HealthTimelineStore::load(&path).is_err());
    fs::remove_file(path).expect("test timeline is removed");
}

#[test]
fn store_rejects_crlf_encoded_store() {
    let path = temp_path("crlf");
    fs::write(&path, "FFINDER-HEALTH-TIMELINE\t1\r\n").expect("CRLF test store writes");

    assert!(HealthTimelineStore::load(&path).is_err());
    fs::remove_file(path).expect("test timeline is removed");
}

#[test]
fn store_rejects_store_without_final_newline() {
    let path = temp_path("missing-final-newline");
    fs::write(&path, "FFINDER-HEALTH-TIMELINE\t1").expect("newline test store writes");

    assert!(HealthTimelineStore::load(&path).is_err());
    fs::remove_file(path).expect("test timeline is removed");
}
