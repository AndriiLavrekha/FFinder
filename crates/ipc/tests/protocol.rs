use ffinder_core_model::{ItemId, SnapshotGeneration};
use ffinder_diagnostics::{DiagnosticEvent, DiagnosticRootId, HealthTimeline};
use ffinder_ipc::{
    CURRENT_PROTOCOL_VERSION, ClientIdentity, FolderRootFreshness, FolderRootStatus,
    FolderRootWatchEventKind, IpcEnvelope, IpcErrorCode, IpcPayload, IpcRequest, IpcResponse,
    MAX_REQUEST_BYTES, MINIMUM_PROTOCOL_VERSION, ProtocolNegotiation, RebuildRequest, RequestId,
    ServiceHealth, StatusResponse, VolumeFreshness, VolumeStatus,
};
use ffinder_query_engine::{SearchResultRow, SearchResultSource};

#[test]
fn envelope_roundtrips_version_request_id_identity_and_status_request() {
    let envelope = IpcEnvelope::request(
        RequestId::new(42),
        ClientIdentity::local_user("S-1-5-21-test"),
        IpcRequest::Status,
    );

    let encoded = envelope.encode();
    let decoded = IpcEnvelope::decode(&encoded).expect("envelope decodes");

    assert_eq!(decoded.version(), CURRENT_PROTOCOL_VERSION);
    assert_eq!(decoded.request_id(), RequestId::new(42));
    assert_eq!(decoded.client_identity().sid(), "S-1-5-21-test");
    assert_eq!(decoded.payload(), &IpcPayload::Request(IpcRequest::Status));
}

#[test]
fn oversized_and_unknown_version_messages_return_structured_errors() {
    let oversized = vec![0_u8; MAX_REQUEST_BYTES + 1];

    assert_eq!(
        IpcEnvelope::decode(&oversized).unwrap_err().code(),
        IpcErrorCode::RequestTooLarge
    );

    let mut encoded = IpcEnvelope::request(
        RequestId::new(1),
        ClientIdentity::local_user("S-1-5-21-test"),
        IpcRequest::Status,
    )
    .encode();
    encoded[0] = CURRENT_PROTOCOL_VERSION + 1;

    assert_eq!(
        IpcEnvelope::decode(&encoded).unwrap_err().code(),
        IpcErrorCode::UnsupportedVersion
    );
}

#[test]
fn malformed_messages_return_structured_decode_errors() {
    assert_eq!(
        IpcEnvelope::decode(&[]).unwrap_err().code(),
        IpcErrorCode::MalformedMessage
    );

    let mut truncated = IpcEnvelope::request(
        RequestId::new(99),
        ClientIdentity::local_user("S-1-5-21-test"),
        IpcRequest::Status,
    )
    .encode();
    truncated.pop();

    assert_eq!(
        IpcEnvelope::decode(&truncated).unwrap_err().code(),
        IpcErrorCode::MalformedMessage
    );
}

#[test]
fn negotiation_accepts_overlapping_version_range_and_rejects_mismatch() {
    let accepted =
        ProtocolNegotiation::negotiate(CURRENT_PROTOCOL_VERSION, CURRENT_PROTOCOL_VERSION)
            .expect("versions overlap");

    assert_eq!(accepted.version(), CURRENT_PROTOCOL_VERSION);

    let rejected =
        ProtocolNegotiation::negotiate(CURRENT_PROTOCOL_VERSION + 1, CURRENT_PROTOCOL_VERSION + 2)
            .unwrap_err();

    assert_eq!(rejected.code(), IpcErrorCode::UnsupportedVersion);
}

#[test]
fn negotiation_serves_full_supported_range() {
    let old_client =
        ProtocolNegotiation::negotiate(MINIMUM_PROTOCOL_VERSION, MINIMUM_PROTOCOL_VERSION)
            .expect("v1-only client overlaps supported range");

    assert_eq!(old_client.version(), MINIMUM_PROTOCOL_VERSION);

    let range_client =
        ProtocolNegotiation::negotiate(MINIMUM_PROTOCOL_VERSION, CURRENT_PROTOCOL_VERSION)
            .expect("client spanning the full supported range overlaps");

    assert_eq!(range_client.version(), CURRENT_PROTOCOL_VERSION);
}

#[test]
fn response_errors_roundtrip_with_stable_code_and_message() {
    let response = IpcEnvelope::response(
        RequestId::new(7),
        IpcResponse::Error {
            code: IpcErrorCode::MalformedMessage,
            message: "bad request".to_owned(),
        },
    );

    let decoded = IpcEnvelope::decode(&response.encode()).expect("response decodes");

    assert_eq!(
        decoded.payload(),
        &IpcPayload::Response(IpcResponse::Error {
            code: IpcErrorCode::MalformedMessage,
            message: "bad request".to_owned(),
        })
    );
}

#[test]
fn overload_error_roundtrips_through_the_ipc_codec() {
    let envelope = IpcEnvelope::response(
        RequestId::new(41),
        IpcResponse::Error {
            code: IpcErrorCode::Overloaded,
            message: "service is temporarily at capacity".to_owned(),
        },
    );

    assert_eq!(IpcEnvelope::decode(&envelope.encode()), Ok(envelope));
}

#[test]
fn status_response_roundtrips_phase05_volume_freshness() {
    let response = IpcEnvelope::response(
        RequestId::new(8),
        IpcResponse::Status(StatusResponse {
            health: ServiceHealth::RebuildRequired,
            generation: Some(SnapshotGeneration::new(42)),
            volumes: vec!["C:\\".to_owned()],
            volume_statuses: vec![VolumeStatus::dirty(
                "C:\\",
                VolumeFreshness::RebuildRequired,
                "journal-mismatch",
            )],
            client_sid: "S-1-5-21-test".to_owned(),
        }),
    );

    let decoded = IpcEnvelope::decode(&response.encode()).expect("response decodes");

    assert_eq!(decoded.payload(), response.payload());
}

#[test]
fn search_response_roundtrips_rows_with_paths() {
    let response = IpcEnvelope::response(
        RequestId::new(9),
        IpcResponse::Search {
            generation: SnapshotGeneration::new(43),
            rows: vec![
                SearchResultRow::new(ItemId::new(1), "C:/src/main.rs"),
                SearchResultRow::new(ItemId::new(2), "C:/src/report, \"draft\".txt"),
            ],
            next_offset: Some(25),
        },
    );

    let decoded = IpcEnvelope::decode(&response.encode()).expect("response decodes");

    assert_eq!(decoded.payload(), response.payload());
}

#[test]
fn search_response_roundtrips_result_source_identity() {
    let response = IpcEnvelope::response(
        RequestId::new(12),
        IpcResponse::Search {
            generation: SnapshotGeneration::new(44),
            rows: vec![
                SearchResultRow::new_with_source(
                    ItemId::new(1),
                    "C:/src/main.rs",
                    SearchResultSource::volume("C:\\"),
                ),
                SearchResultRow::new_with_source(
                    ItemId::new(2),
                    "D:/shared/report.txt",
                    SearchResultSource::folder_root("folder-root-1"),
                ),
            ],
            next_offset: None,
        },
    );

    let decoded = IpcEnvelope::decode(&response.encode()).expect("response decodes");

    assert_eq!(decoded.payload(), response.payload());
}

#[test]
fn rebuild_request_and_response_roundtrip() {
    let request = IpcEnvelope::request(
        RequestId::new(10),
        ClientIdentity::local_user("S-1-5-21-test"),
        IpcRequest::Rebuild(RebuildRequest {
            target: "C:\\".to_owned(),
            force: true,
        }),
    );

    let decoded_request = IpcEnvelope::decode(&request.encode()).expect("request decodes");

    assert_eq!(decoded_request.payload(), request.payload());

    let response = IpcEnvelope::response(
        RequestId::new(10),
        IpcResponse::RebuildAccepted {
            target: "C:\\".to_owned(),
        },
    );

    let decoded_response = IpcEnvelope::decode(&response.encode()).expect("response decodes");

    assert_eq!(decoded_response.payload(), response.payload());
}

#[test]
fn folder_roots_request_and_response_roundtrip() {
    let request = IpcEnvelope::request(
        RequestId::new(13),
        ClientIdentity::local_user("S-1-5-21-test"),
        IpcRequest::FolderRoots,
    );

    let decoded_request = IpcEnvelope::decode(&request.encode()).expect("request decodes");

    assert_eq!(decoded_request.payload(), request.payload());

    let response = IpcEnvelope::response(
        RequestId::new(13),
        IpcResponse::FolderRoots {
            roots: vec![
                FolderRootStatus::stale("folder-root-1", "D:/shared", "recursive scan"),
                FolderRootStatus::offline(
                    "offline-root",
                    "Z:/share",
                    "folder root is not available",
                ),
                FolderRootStatus::fresh("local-root", "C:/Users/example/Documents"),
            ],
        },
    );

    let decoded_response = IpcEnvelope::decode(&response.encode()).expect("response decodes");

    assert_eq!(decoded_response.payload(), response.payload());
    if let IpcPayload::Response(IpcResponse::FolderRoots { roots }) = decoded_response.payload() {
        assert_eq!(roots[0].freshness, FolderRootFreshness::Stale);
        assert_eq!(roots[1].freshness, FolderRootFreshness::Offline);
    } else {
        panic!("expected folder roots response");
    }
}

#[test]
fn folder_root_mutation_requests_and_responses_roundtrip() {
    let add = IpcEnvelope::request(
        RequestId::new(14),
        ClientIdentity::local_user("S-1-5-21-test"),
        IpcRequest::FolderRootAdd {
            id: "docs-root".to_owned(),
            path: "D:/shared/docs".to_owned(),
        },
    );
    let decoded_add = IpcEnvelope::decode(&add.encode()).expect("add request decodes");
    assert_eq!(decoded_add.payload(), add.payload());

    let remove = IpcEnvelope::request(
        RequestId::new(15),
        ClientIdentity::local_user("S-1-5-21-test"),
        IpcRequest::FolderRootRemove {
            id: "docs-root".to_owned(),
        },
    );
    let decoded_remove = IpcEnvelope::decode(&remove.encode()).expect("remove request decodes");
    assert_eq!(decoded_remove.payload(), remove.payload());

    let rebuild = IpcEnvelope::request(
        RequestId::new(16),
        ClientIdentity::local_user("S-1-5-21-test"),
        IpcRequest::FolderRootRebuild {
            id: "docs-root".to_owned(),
            force: true,
        },
    );
    let decoded_rebuild = IpcEnvelope::decode(&rebuild.encode()).expect("rebuild request decodes");
    assert_eq!(decoded_rebuild.payload(), rebuild.payload());

    let changed = IpcEnvelope::response(
        RequestId::new(14),
        IpcResponse::FolderRootChanged {
            root: FolderRootStatus::stale(
                "docs-root",
                "D:/shared/docs",
                "configured; scan required",
            ),
        },
    );
    let decoded_changed = IpcEnvelope::decode(&changed.encode()).expect("change response decodes");
    assert_eq!(decoded_changed.payload(), changed.payload());

    let removed = IpcEnvelope::response(
        RequestId::new(15),
        IpcResponse::FolderRootRemoved {
            id: "docs-root".to_owned(),
        },
    );
    let decoded_removed = IpcEnvelope::decode(&removed.encode()).expect("remove response decodes");
    assert_eq!(decoded_removed.payload(), removed.payload());

    let rebuilt = IpcEnvelope::response(
        RequestId::new(16),
        IpcResponse::FolderRootRebuilt {
            root: FolderRootStatus::stale(
                "docs-root",
                "D:/shared/docs",
                "recursive scan completed; stale until reconciliation",
            ),
            generation: SnapshotGeneration::new(17),
            indexed_entries: 3,
        },
    );
    let decoded_rebuilt = IpcEnvelope::decode(&rebuilt.encode()).expect("rebuilt response decodes");
    assert_eq!(decoded_rebuilt.payload(), rebuilt.payload());
}

#[test]
fn folder_root_watch_and_reconcile_requests_roundtrip() {
    let watched = IpcEnvelope::request(
        RequestId::new(17),
        ClientIdentity::local_user("S-1-5-21-test"),
        IpcRequest::FolderRootWatchEvent {
            id: "docs-root".to_owned(),
            kind: FolderRootWatchEventKind::Modified,
            path: "D:/shared/docs/report.txt".to_owned(),
        },
    );
    let decoded_watched = IpcEnvelope::decode(&watched.encode()).expect("watch request decodes");
    assert_eq!(decoded_watched.payload(), watched.payload());

    let reconcile = IpcEnvelope::request(
        RequestId::new(18),
        ClientIdentity::local_user("S-1-5-21-test"),
        IpcRequest::FolderRootReconcile {
            id: "docs-root".to_owned(),
            force: true,
        },
    );
    let decoded_reconcile =
        IpcEnvelope::decode(&reconcile.encode()).expect("reconcile request decodes");
    assert_eq!(decoded_reconcile.payload(), reconcile.payload());

    let reconciled = IpcEnvelope::response(
        RequestId::new(18),
        IpcResponse::FolderRootReconciled {
            root: FolderRootStatus::stale(
                "docs-root",
                "D:/shared/docs",
                "reconciliation completed; stale until watcher baseline is active",
            ),
            generation: SnapshotGeneration::new(19),
            indexed_entries: 4,
        },
    );
    let decoded_reconciled =
        IpcEnvelope::decode(&reconciled.encode()).expect("reconciled response decodes");
    assert_eq!(decoded_reconciled.payload(), reconciled.payload());
}

#[test]
fn shutdown_request_and_responses_round_trip_under_protocol_v3() {
    assert_eq!(CURRENT_PROTOCOL_VERSION, 3);
    assert_eq!(MINIMUM_PROTOCOL_VERSION, 1);

    let request = IpcEnvelope::request(
        RequestId::new(20),
        ClientIdentity::local_user("S-1-5-21-test"),
        IpcRequest::Shutdown,
    );
    let decoded_request = IpcEnvelope::decode(&request.encode()).expect("shutdown request decodes");
    assert_eq!(decoded_request.payload(), request.payload());

    let accepted = IpcEnvelope::response(RequestId::new(20), IpcResponse::ShutdownAccepted);
    let decoded_accepted =
        IpcEnvelope::decode(&accepted.encode()).expect("shutdown accepted response decodes");
    assert_eq!(decoded_accepted.payload(), accepted.payload());

    let denied = IpcEnvelope::response(
        RequestId::new(20),
        IpcResponse::Error {
            code: IpcErrorCode::PermissionDenied,
            message: "shutdown requires elevated privileges".to_owned(),
        },
    );
    let decoded_denied =
        IpcEnvelope::decode(&denied.encode()).expect("shutdown denied response decodes");
    assert_eq!(decoded_denied.payload(), denied.payload());
}

#[test]
fn diagnostics_protocol_v3_preserves_shutdown_payload_tags() {
    let request = IpcEnvelope::request(
        RequestId::new(23),
        ClientIdentity::local_user("S-1-5-21-test"),
        IpcRequest::Shutdown,
    );
    let response = IpcEnvelope::response(RequestId::new(23), IpcResponse::ShutdownAccepted);

    assert_eq!(*request.encode().last().unwrap(), 12);
    assert_eq!(*response.encode().last().unwrap(), 112);
}

#[test]
fn diagnostics_timeline_roundtrips_without_configured_root_text() {
    let root_id = DiagnosticRootId::assigned(7);
    let mut timeline = HealthTimeline::new();
    timeline.record(DiagnosticEvent::service_started(100));
    timeline.mark_reconcile_succeeded(root_id, 101);

    let request = IpcEnvelope::request(
        RequestId::new(21),
        ClientIdentity::local_user("S-1-5-21-test"),
        IpcRequest::DiagnosticsTimeline,
    );
    let response = IpcEnvelope::response(
        RequestId::new(21),
        IpcResponse::DiagnosticsTimeline { timeline },
    );

    assert_eq!(IpcEnvelope::decode(&request.encode()).unwrap(), request);
    assert_eq!(IpcEnvelope::decode(&response.encode()).unwrap(), response);
    assert!(
        !response
            .encode()
            .windows("docs-root".len())
            .any(|window| window == b"docs-root")
    );
}

#[test]
fn diagnostics_timeline_roundtrip_retains_reconcile_timestamp_after_event_eviction() {
    let root_id = DiagnosticRootId::assigned(1);
    let mut timeline = HealthTimeline::new();
    timeline.mark_reconcile_succeeded(root_id, 1);
    for timestamp_ms in 2..=257 {
        timeline.record(DiagnosticEvent::service_started(timestamp_ms));
    }
    assert_eq!(timeline.events().len(), 256);
    assert_eq!(timeline.successful_reconciles().len(), 1);

    let envelope = IpcEnvelope::response(
        RequestId::new(24),
        IpcResponse::DiagnosticsTimeline { timeline },
    );

    assert_eq!(IpcEnvelope::decode(&envelope.encode()).unwrap(), envelope);
}

#[test]
fn diagnostics_timeline_roundtrip_supports_more_than_256_reconcile_timestamps() {
    let mut timeline = HealthTimeline::new();
    for slot in 1..=257 {
        timeline.mark_reconcile_succeeded(DiagnosticRootId::assigned(slot), slot);
    }
    assert_eq!(timeline.events().len(), 256);
    assert_eq!(timeline.successful_reconciles().len(), 257);

    let envelope = IpcEnvelope::response(
        RequestId::new(25),
        IpcResponse::DiagnosticsTimeline { timeline },
    );

    assert_eq!(IpcEnvelope::decode(&envelope.encode()).unwrap(), envelope);
}

#[test]
fn portable_child_restarted_request_roundtrips_without_caller_supplied_data() {
    let envelope = IpcEnvelope::request(
        RequestId::new(22),
        ClientIdentity::local_user("S-1-5-21-test"),
        IpcRequest::PortableChildRestarted,
    );

    assert_eq!(IpcEnvelope::decode(&envelope.encode()).unwrap(), envelope);

    let acknowledgement = IpcEnvelope::response(
        RequestId::new(22),
        IpcResponse::PortableChildRestartedAccepted,
    );
    assert_eq!(
        IpcEnvelope::decode(&acknowledgement.encode()).unwrap(),
        acknowledgement
    );
}

#[test]
fn permission_denied_error_code_roundtrips() {
    let response = IpcEnvelope::response(
        RequestId::new(11),
        IpcResponse::Error {
            code: IpcErrorCode::PermissionDenied,
            message: "not authorized".to_owned(),
        },
    );

    let decoded = IpcEnvelope::decode(&response.encode()).expect("response decodes");

    assert_eq!(decoded.payload(), response.payload());
}
