use ffinder_core_model::{ItemId, ItemKind, SnapshotGeneration};
use ffinder_diagnostics::{
    DiagnosticEventKind, DiagnosticReason, DiagnosticSubject, HealthTimeline, HealthTimelineStore,
};
use ffinder_folder_index::FolderRootConfigStore;
use ffinder_ipc::{
    CancelRequest, ClientIdentity, FolderRootFreshness, FolderRootStatus, FolderRootWatchEventKind,
    IpcErrorCode, IpcRequest, IpcResponse, PageSpec, RebuildRequest, SearchRequest, ServiceCore,
    ServiceHealth, ServiceLimits, ServiceState, ShutdownPolicy, StatusResponse, VolumeFreshness,
    VolumeStatus,
};
use ffinder_query_engine::SearchDocument;
use ffinder_query_engine::SearchResultRow;

fn temp_ipc_path(name: &str) -> std::path::PathBuf {
    let unique = format!(
        "ffinder-ipc-{}-{}",
        std::process::id(),
        name.replace([' ', ':', '\\', '/'], "_")
    );
    std::env::temp_dir().join(unique)
}

#[test]
fn service_core_reports_status_with_identity_and_generation() {
    let service = ServiceCore::new(ServiceState::ready(
        SnapshotGeneration::new(11),
        vec!["C:\\".to_owned()],
        vec![],
    ));
    let identity = ClientIdentity::local_user("S-1-5-21-test");

    let response = service.handle_request(identity.clone(), IpcRequest::Status);

    assert_eq!(
        response,
        IpcResponse::Status(StatusResponse {
            health: ServiceHealth::Ready,
            generation: Some(SnapshotGeneration::new(11)),
            volumes: vec!["C:\\".to_owned()],
            volume_statuses: vec![VolumeStatus::fresh("C:\\")],
            client_sid: identity.sid().to_owned(),
        })
    );
}

#[test]
fn service_core_reports_phase05_dirty_volume_freshness_in_status() {
    let service = ServiceCore::new(ServiceState::with_volume_statuses(
        Some(SnapshotGeneration::new(12)),
        ServiceHealth::RebuildRequired,
        vec![VolumeStatus::dirty(
            "C:\\",
            VolumeFreshness::RebuildRequired,
            "journal-mismatch",
        )],
        vec![],
    ));
    let identity = ClientIdentity::local_user("S-1-5-21-test");

    let response = service.handle_request(identity.clone(), IpcRequest::Status);

    assert_eq!(
        response,
        IpcResponse::Status(StatusResponse {
            health: ServiceHealth::RebuildRequired,
            generation: Some(SnapshotGeneration::new(12)),
            volumes: vec!["C:\\".to_owned()],
            volume_statuses: vec![VolumeStatus::dirty(
                "C:\\",
                VolumeFreshness::RebuildRequired,
                "journal-mismatch",
            )],
            client_sid: identity.sid().to_owned(),
        })
    );
}

#[test]
fn service_core_reports_folder_roots_with_stale_and_offline_state() {
    let service = ServiceCore::new(
        ServiceState::ready(SnapshotGeneration::new(13), vec!["C:\\".to_owned()], vec![])
            .with_folder_roots(vec![
                FolderRootStatus::stale("folder-root-1", "D:/shared", "recursive scan"),
                FolderRootStatus::offline(
                    "offline-root",
                    "Z:/share",
                    "folder root is not available",
                ),
            ]),
    );

    let response = service.handle_request(
        ClientIdentity::local_user("S-1-5-21-test"),
        IpcRequest::FolderRoots,
    );

    assert_eq!(
        response,
        IpcResponse::FolderRoots {
            roots: vec![
                FolderRootStatus::stale("folder-root-1", "D:/shared", "recursive scan"),
                FolderRootStatus::offline(
                    "offline-root",
                    "Z:/share",
                    "folder root is not available"
                ),
            ],
        }
    );
    if let IpcResponse::FolderRoots { roots } = response {
        assert_eq!(roots[0].freshness, FolderRootFreshness::Stale);
    }
}

#[test]
fn service_core_adds_and_removes_folder_roots_in_memory_without_scanning() {
    let service = ServiceCore::new(ServiceState::ready(
        SnapshotGeneration::new(14),
        vec!["C:\\".to_owned()],
        vec![],
    ));
    let identity = ClientIdentity::local_user("S-1-5-21-test");

    let added = service.handle_request(
        identity.clone(),
        IpcRequest::FolderRootAdd {
            id: "docs-root".to_owned(),
            path: "D:/shared/docs".to_owned(),
        },
    );

    assert_eq!(
        added,
        IpcResponse::FolderRootChanged {
            root: FolderRootStatus::stale(
                "docs-root",
                "D:/shared/docs",
                "configured; scan required"
            ),
        }
    );

    assert_eq!(
        service.handle_request(identity.clone(), IpcRequest::FolderRoots),
        IpcResponse::FolderRoots {
            roots: vec![FolderRootStatus::stale(
                "docs-root",
                "D:/shared/docs",
                "configured; scan required"
            )],
        }
    );

    let duplicate = service.handle_request(
        identity.clone(),
        IpcRequest::FolderRootAdd {
            id: "docs-root".to_owned(),
            path: "D:/other".to_owned(),
        },
    );
    assert_eq!(duplicate.error_code(), Some(IpcErrorCode::AlreadyExists));

    assert_eq!(
        service.handle_request(
            identity.clone(),
            IpcRequest::FolderRootRemove {
                id: "docs-root".to_owned(),
            },
        ),
        IpcResponse::FolderRootRemoved {
            id: "docs-root".to_owned(),
        }
    );
    assert_eq!(
        service.handle_request(identity.clone(), IpcRequest::FolderRoots),
        IpcResponse::FolderRoots { roots: vec![] }
    );

    let missing = service.handle_request(
        identity,
        IpcRequest::FolderRootRemove {
            id: "docs-root".to_owned(),
        },
    );
    assert_eq!(missing.error_code(), Some(IpcErrorCode::NotFound));
}

#[test]
fn service_core_persists_folder_root_mutations_to_config_file_without_scanning() {
    let config_path = temp_ipc_path("service_core_persists_folder_root_mutations.config");
    let _ = std::fs::remove_file(&config_path);
    let service = ServiceCore::with_folder_root_config_file(
        ServiceState::ready(SnapshotGeneration::new(15), vec!["C:\\".to_owned()], vec![]),
        ServiceLimits::default(),
        config_path.clone(),
    )
    .expect("service config loads");
    let identity = ClientIdentity::local_user("S-1-5-21-test");

    assert_eq!(
        service.handle_request(
            identity.clone(),
            IpcRequest::FolderRootAdd {
                id: "docs-root".to_owned(),
                path: "D:/shared/docs".to_owned(),
            },
        ),
        IpcResponse::FolderRootChanged {
            root: FolderRootStatus::stale(
                "docs-root",
                "D:/shared/docs",
                "configured; scan required",
            ),
        }
    );

    let stored = FolderRootConfigStore::from_text(&std::fs::read_to_string(&config_path).unwrap())
        .expect("persisted config decodes");
    assert_eq!(stored.roots().len(), 1);
    assert_eq!(stored.roots()[0].id().as_str(), "docs-root");
    assert_eq!(
        stored.roots()[0].root_path(),
        std::path::PathBuf::from("D:/shared/docs")
    );

    let reloaded = ServiceCore::with_folder_root_config_file(
        ServiceState::ready(SnapshotGeneration::new(16), vec!["C:\\".to_owned()], vec![]),
        ServiceLimits::default(),
        config_path.clone(),
    )
    .expect("service config reloads");
    assert_eq!(
        reloaded.handle_request(identity.clone(), IpcRequest::FolderRoots),
        IpcResponse::FolderRoots {
            roots: vec![FolderRootStatus::stale(
                "docs-root",
                "D:/shared/docs",
                "configured; scan required",
            )],
        }
    );

    assert_eq!(
        reloaded.handle_request(
            identity,
            IpcRequest::FolderRootRemove {
                id: "docs-root".to_owned(),
            },
        ),
        IpcResponse::FolderRootRemoved {
            id: "docs-root".to_owned(),
        }
    );
    let stored = FolderRootConfigStore::from_text(&std::fs::read_to_string(&config_path).unwrap())
        .expect("persisted config decodes");
    assert!(stored.roots().is_empty());
    let _ = std::fs::remove_file(config_path);
}

#[test]
fn malformed_diagnostic_registry_never_blocks_service_core_startup() {
    let config_path = temp_ipc_path("malformed_diagnostic_registry.config");
    let registry_path = config_path.with_extension("diagnostic-roots");
    let _ = std::fs::remove_file(&config_path);
    let _ = std::fs::remove_file(&registry_path);
    std::fs::write(
        &config_path,
        "ffinder-folder-roots-v1\nroot\tdocs\tD:/docs\nend\n",
    )
    .unwrap();
    std::fs::write(&registry_path, "not a diagnostic registry\n").unwrap();

    let service = ServiceCore::with_folder_root_config_file(
        ServiceState::ready(SnapshotGeneration::new(17), vec!["C:\\".to_owned()], vec![]),
        ServiceLimits::default(),
        config_path.clone(),
    )
    .expect("diagnostic registry load failure is best-effort");
    service.record_watcher_failure("docs", DiagnosticReason::WatcherUnavailable, 18);

    assert_eq!(
        service.folder_root_paths().get("docs"),
        Some(&std::path::PathBuf::from("D:/docs"))
    );
    assert_eq!(service.diagnostics_timeline().events().len(), 1);

    let _ = std::fs::remove_file(config_path);
    let _ = std::fs::remove_file(registry_path);
}

#[test]
fn diagnostic_registry_write_failure_never_blocks_folder_root_add() {
    let config_path = temp_ipc_path("diagnostic_registry_write_failure.config");
    let registry_path = config_path.with_extension("diagnostic-roots");
    let _ = std::fs::remove_file(&config_path);
    let _ = std::fs::remove_file(&registry_path);
    let _ = std::fs::remove_dir_all(&registry_path);
    std::fs::create_dir(&registry_path).unwrap();

    let service = ServiceCore::with_folder_root_config_file(
        ServiceState::ready(SnapshotGeneration::new(18), vec!["C:\\".to_owned()], vec![]),
        ServiceLimits::default(),
        config_path.clone(),
    )
    .expect("diagnostic registry read failure is best-effort");
    let response = service.handle_request(
        ClientIdentity::service(),
        IpcRequest::FolderRootAdd {
            id: "docs".to_owned(),
            path: "D:/docs".to_owned(),
        },
    );

    assert!(matches!(response, IpcResponse::FolderRootChanged { .. }));
    assert_eq!(
        service.folder_root_paths().get("docs"),
        Some(&std::path::PathBuf::from("D:/docs"))
    );
    let stored = FolderRootConfigStore::from_text(&std::fs::read_to_string(&config_path).unwrap())
        .expect("authoritative folder-root config remains valid");
    assert_eq!(stored.roots().len(), 1);

    let _ = std::fs::remove_file(config_path);
    let _ = std::fs::remove_dir_all(registry_path);
}

#[test]
fn diagnostic_registry_assignment_failure_never_blocks_folder_root_add() {
    let config_path = temp_ipc_path("diagnostic_registry_assignment_failure.config");
    let registry_path = config_path.with_extension("diagnostic-roots");
    let _ = std::fs::remove_file(&config_path);
    let _ = std::fs::remove_file(&registry_path);
    std::fs::write(
        &registry_path,
        "FFINDER-DIAGNOSTIC-ROOT-REGISTRY\t1\nnext\t18446744073709551615\n",
    )
    .unwrap();

    let service = ServiceCore::with_folder_root_config_file(
        ServiceState::ready(SnapshotGeneration::new(19), vec!["C:\\".to_owned()], vec![]),
        ServiceLimits::default(),
        config_path.clone(),
    )
    .expect("service initializes");
    let response = service.handle_request(
        ClientIdentity::service(),
        IpcRequest::FolderRootAdd {
            id: "docs".to_owned(),
            path: "D:/docs".to_owned(),
        },
    );

    assert!(matches!(response, IpcResponse::FolderRootChanged { .. }));
    assert_eq!(
        service.folder_root_paths().get("docs"),
        Some(&std::path::PathBuf::from("D:/docs"))
    );
    let stored = FolderRootConfigStore::from_text(&std::fs::read_to_string(&config_path).unwrap())
        .expect("authoritative folder-root config remains valid");
    assert_eq!(stored.roots().len(), 1);

    let _ = std::fs::remove_file(config_path);
    let _ = std::fs::remove_file(registry_path);
}

#[test]
fn service_core_rebuilds_folder_root_into_search_index_without_claiming_freshness() {
    let root_dir = temp_ipc_path("service_core_rebuilds_folder_root");
    let config_path = temp_ipc_path("service_core_rebuilds_folder_root.config");
    let _ = std::fs::remove_dir_all(&root_dir);
    let _ = std::fs::remove_file(&config_path);
    std::fs::create_dir_all(root_dir.join("notes")).unwrap();
    std::fs::write(root_dir.join("notes").join("alpha-report.txt"), "alpha").unwrap();

    let service = ServiceCore::with_folder_root_config_file(
        ServiceState::ready(SnapshotGeneration::new(20), vec!["C:\\".to_owned()], vec![]),
        ServiceLimits::default(),
        config_path.clone(),
    )
    .expect("service config loads");
    let identity = ClientIdentity::local_user("S-1-5-21-test");
    service.handle_request(
        identity.clone(),
        IpcRequest::FolderRootAdd {
            id: "docs-root".to_owned(),
            path: root_dir.to_string_lossy().to_string(),
        },
    );

    assert_eq!(
        service.handle_request(
            identity.clone(),
            IpcRequest::FolderRootRebuild {
                id: "docs-root".to_owned(),
                force: true,
            },
        ),
        IpcResponse::FolderRootRebuilt {
            root: FolderRootStatus::stale(
                "docs-root",
                root_dir.to_string_lossy(),
                "recursive scan completed; stale until reconciliation",
            ),
            generation: SnapshotGeneration::new(21),
            indexed_entries: 2,
        }
    );

    let response = service.handle_request(
        identity,
        IpcRequest::Search(SearchRequest {
            query: "alpha-report".to_owned(),
            page: PageSpec {
                offset: 0,
                limit: 10,
            },
            cancellation_id: None,
        }),
    );

    let IpcResponse::Search {
        generation,
        rows,
        next_offset,
    } = response
    else {
        panic!("expected search response after folder rebuild");
    };
    assert_eq!(generation, SnapshotGeneration::new(21));
    assert_eq!(next_offset, None);
    assert_eq!(rows.len(), 1);
    assert!(rows[0].path().ends_with("alpha-report.txt"));
    assert_eq!(
        rows[0].source(),
        &ffinder_query_engine::SearchResultSource::folder_root("docs-root")
    );

    assert_eq!(
        service
            .handle_request(
                ClientIdentity::local_user("S-1-5-21-test"),
                IpcRequest::FolderRootRebuild {
                    id: "docs-root".to_owned(),
                    force: false,
                },
            )
            .error_code(),
        Some(IpcErrorCode::PermissionDenied)
    );

    let _ = std::fs::remove_file(config_path);
    let _ = std::fs::remove_dir_all(root_dir);
}

#[test]
fn service_core_marks_folder_root_stale_on_watch_event_and_recovers_with_reconciliation() {
    let root_dir = temp_ipc_path("service_core_reconciles_folder_root");
    let config_path = temp_ipc_path("service_core_reconciles_folder_root.config");
    let _ = std::fs::remove_dir_all(&root_dir);
    let _ = std::fs::remove_file(&config_path);
    std::fs::create_dir_all(&root_dir).unwrap();
    std::fs::write(root_dir.join("old-report.txt"), "old").unwrap();

    let service = ServiceCore::with_folder_root_config_file(
        ServiceState::ready(SnapshotGeneration::new(30), vec!["C:\\".to_owned()], vec![]),
        ServiceLimits::default(),
        config_path.clone(),
    )
    .expect("service config loads");
    let identity = ClientIdentity::local_user("S-1-5-21-test");
    service.handle_request(
        identity.clone(),
        IpcRequest::FolderRootAdd {
            id: "docs-root".to_owned(),
            path: root_dir.to_string_lossy().to_string(),
        },
    );
    service.handle_request(
        identity.clone(),
        IpcRequest::FolderRootRebuild {
            id: "docs-root".to_owned(),
            force: true,
        },
    );

    std::fs::write(root_dir.join("new-report.txt"), "new").unwrap();
    assert_eq!(
        service.handle_request(
            identity.clone(),
            IpcRequest::FolderRootWatchEvent {
                id: "docs-root".to_owned(),
                kind: FolderRootWatchEventKind::Created,
                path: root_dir
                    .join("new-report.txt")
                    .to_string_lossy()
                    .to_string(),
            },
        ),
        IpcResponse::FolderRootChanged {
            root: FolderRootStatus::stale(
                "docs-root",
                root_dir.to_string_lossy(),
                "watch event observed; reconciliation required",
            ),
        }
    );

    let pre_reconcile = service.handle_request(
        identity.clone(),
        IpcRequest::Search(SearchRequest {
            query: "new-report".to_owned(),
            page: PageSpec {
                offset: 0,
                limit: 10,
            },
            cancellation_id: None,
        }),
    );
    assert_eq!(
        pre_reconcile,
        IpcResponse::Search {
            generation: SnapshotGeneration::new(31),
            rows: vec![],
            next_offset: None,
        }
    );

    assert_eq!(
        service.handle_request(
            identity.clone(),
            IpcRequest::FolderRootReconcile {
                id: "docs-root".to_owned(),
                force: true,
            },
        ),
        IpcResponse::FolderRootReconciled {
            root: FolderRootStatus::stale(
                "docs-root",
                root_dir.to_string_lossy(),
                "reconciliation completed; stale until watcher baseline is active",
            ),
            generation: SnapshotGeneration::new(32),
            indexed_entries: 2,
        }
    );

    let post_reconcile = service.handle_request(
        identity.clone(),
        IpcRequest::Search(SearchRequest {
            query: "new-report".to_owned(),
            page: PageSpec {
                offset: 0,
                limit: 10,
            },
            cancellation_id: None,
        }),
    );
    let IpcResponse::Search {
        generation,
        rows,
        next_offset,
    } = post_reconcile
    else {
        panic!("expected search response after reconciliation");
    };
    assert_eq!(generation, SnapshotGeneration::new(32));
    assert_eq!(next_offset, None);
    assert_eq!(rows.len(), 1);
    assert!(rows[0].path().ends_with("new-report.txt"));

    assert_eq!(
        service
            .handle_request(
                identity,
                IpcRequest::FolderRootReconcile {
                    id: "docs-root".to_owned(),
                    force: false,
                },
            )
            .error_code(),
        Some(IpcErrorCode::PermissionDenied)
    );

    let _ = std::fs::remove_file(config_path);
    let _ = std::fs::remove_dir_all(root_dir);
}

#[test]
fn service_core_records_typed_lifecycle_denial_and_portable_restart_events() {
    let service = ServiceCore::new(ServiceState::ready(
        SnapshotGeneration::new(35),
        vec!["C:\\".to_owned()],
        vec![],
    ));

    service.record_service_started(10);
    service.record_service_stopped(11);
    assert_eq!(
        service.handle_request(
            ClientIdentity::local_user("S-1-5-21-private-client"),
            IpcRequest::Shutdown,
        ),
        IpcResponse::Error {
            code: IpcErrorCode::PermissionDenied,
            message: "shutdown requires authorization".to_owned(),
        }
    );
    assert_eq!(
        service.handle_request(
            ClientIdentity::local_user("S-1-5-21-test"),
            IpcRequest::PortableChildRestarted,
        ),
        IpcResponse::PortableChildRestartedAccepted
    );

    let timeline = service.diagnostics_timeline();
    assert_eq!(
        timeline
            .events()
            .iter()
            .map(|event| event.kind())
            .collect::<Vec<_>>(),
        vec![
            DiagnosticEventKind::ServiceStarted,
            DiagnosticEventKind::ServiceStopped,
            DiagnosticEventKind::IpcDenied,
            DiagnosticEventKind::PortableChildRestarted,
        ]
    );
    assert!(
        timeline
            .events()
            .iter()
            .all(|event| !matches!(event.subject(), DiagnosticSubject::FolderRoot(_)))
    );
}

#[test]
fn persisted_diagnostics_recorder_retains_events_across_restart() {
    let config_path = temp_ipc_path("persisted_diagnostics_recorder.config");
    let timeline_path = temp_ipc_path("persisted_diagnostics_recorder.timeline");
    let _ = std::fs::remove_file(&config_path);
    let _ = std::fs::remove_file(&timeline_path);
    std::fs::write(
        &config_path,
        "ffinder-folder-roots-v1\nroot\tdocs\tD:/docs\nend\n",
    )
    .expect("folder-root config writes");

    let state = ServiceState::ready(SnapshotGeneration::new(46), vec![], vec![]);
    let first = ServiceCore::with_folder_root_config_file(
        state.clone(),
        ServiceLimits::default(),
        config_path.clone(),
    )
    .expect("first service initializes");
    first.enable_persisted_diagnostics(HealthTimeline::new(), timeline_path.clone());
    first.record_service_started(10);
    first.record_watcher_failure("docs", DiagnosticReason::WatcherUnavailable, 11);
    let first_timeline = HealthTimelineStore::load(&timeline_path).expect("first timeline saves");
    assert_eq!(first_timeline.events().len(), 2);

    let restarted = ServiceCore::with_folder_root_config_file(
        state,
        ServiceLimits::default(),
        config_path.clone(),
    )
    .expect("restarted service initializes");
    restarted.enable_persisted_diagnostics(first_timeline, timeline_path.clone());
    restarted.record_service_stopped(12);
    let persisted = HealthTimelineStore::load(&timeline_path).expect("restarted timeline saves");
    assert_eq!(
        persisted
            .events()
            .iter()
            .map(|event| event.kind())
            .collect::<Vec<_>>(),
        vec![
            DiagnosticEventKind::ServiceStarted,
            DiagnosticEventKind::WatcherFailed,
            DiagnosticEventKind::ServiceStopped,
        ]
    );

    let _ = std::fs::remove_file(&timeline_path);
    let _ = std::fs::remove_file(&config_path);
    let _ = std::fs::remove_file(config_path.with_extension("diagnostic-roots"));
}

#[test]
fn successful_reconcile_updates_authoritative_timestamp_but_failed_reconcile_does_not() {
    let root_dir = temp_ipc_path("diagnostics_reconcile_root");
    let config_path = temp_ipc_path("diagnostics_reconcile.config");
    let _ = std::fs::remove_dir_all(&root_dir);
    let _ = std::fs::remove_file(&config_path);
    std::fs::create_dir_all(&root_dir).unwrap();
    std::fs::write(root_dir.join("report.txt"), "report").unwrap();

    let service = ServiceCore::with_folder_root_config_file(
        ServiceState::ready(SnapshotGeneration::new(36), vec!["C:\\".to_owned()], vec![]),
        ServiceLimits::default(),
        config_path.clone(),
    )
    .expect("service config loads");
    let identity = ClientIdentity::service();
    service.handle_request(
        identity.clone(),
        IpcRequest::FolderRootAdd {
            id: "docs".to_owned(),
            path: root_dir.to_string_lossy().to_string(),
        },
    );

    assert_eq!(
        service
            .handle_request(
                identity.clone(),
                IpcRequest::FolderRootReconcile {
                    id: "docs".to_owned(),
                    force: false,
                },
            )
            .error_code(),
        Some(IpcErrorCode::PermissionDenied)
    );
    assert!(service.diagnostics_timeline().events().is_empty());
    assert!(
        service
            .diagnostics_timeline()
            .successful_reconciles()
            .is_empty()
    );

    let success = service.handle_request(
        identity,
        IpcRequest::FolderRootReconcile {
            id: "docs".to_owned(),
            force: true,
        },
    );
    assert!(matches!(success, IpcResponse::FolderRootReconciled { .. }));
    let timeline = service.diagnostics_timeline();
    assert_eq!(timeline.successful_reconciles().len(), 1);
    assert!(timeline.events().iter().any(|event| {
        event.kind() == DiagnosticEventKind::ReconciliationSucceeded
            && matches!(event.subject(), DiagnosticSubject::FolderRoot(_))
    }));

    let _ = std::fs::remove_file(config_path);
    let _ = std::fs::remove_dir_all(root_dir);
}

#[test]
fn removing_root_clears_its_successful_reconcile_timestamp_but_keeps_history() {
    let root_dir = temp_ipc_path("diagnostics_removed_root");
    let config_path = temp_ipc_path("diagnostics_removed_root.config");
    let timeline_path = temp_ipc_path("diagnostics_removed_root.timeline");
    let _ = std::fs::remove_dir_all(&root_dir);
    let _ = std::fs::remove_file(&config_path);
    let _ = std::fs::remove_file(&timeline_path);
    std::fs::create_dir_all(&root_dir).unwrap();
    std::fs::write(root_dir.join("report.txt"), "report").unwrap();

    let service = ServiceCore::with_folder_root_config_file(
        ServiceState::ready(SnapshotGeneration::new(37), vec!["C:\\".to_owned()], vec![]),
        ServiceLimits::default(),
        config_path.clone(),
    )
    .expect("service config loads");
    service.enable_persisted_diagnostics(HealthTimeline::new(), timeline_path.clone());
    let identity = ClientIdentity::service();
    assert!(matches!(
        service.handle_request(
            identity.clone(),
            IpcRequest::FolderRootAdd {
                id: "docs".to_owned(),
                path: root_dir.to_string_lossy().to_string(),
            },
        ),
        IpcResponse::FolderRootChanged { .. }
    ));
    assert!(matches!(
        service.handle_request(
            identity.clone(),
            IpcRequest::FolderRootReconcile {
                id: "docs".to_owned(),
                force: true,
            },
        ),
        IpcResponse::FolderRootReconciled { .. }
    ));
    let before_remove = service.diagnostics_timeline();
    assert_eq!(before_remove.successful_reconciles().len(), 1);
    let diagnostic_root_id = *before_remove.successful_reconciles().keys().next().unwrap();

    assert_eq!(
        service.handle_request(
            identity,
            IpcRequest::FolderRootRemove {
                id: "docs".to_owned(),
            },
        ),
        IpcResponse::FolderRootRemoved {
            id: "docs".to_owned(),
        }
    );

    let after_remove = service.diagnostics_timeline();
    assert_eq!(
        after_remove.last_successful_reconcile_ms(&diagnostic_root_id),
        None
    );
    assert!(
        after_remove
            .events()
            .iter()
            .any(|event| { event.kind() == DiagnosticEventKind::ReconciliationSucceeded })
    );
    let persisted = HealthTimelineStore::load(&timeline_path).unwrap();
    assert_eq!(
        persisted.last_successful_reconcile_ms(&diagnostic_root_id),
        None
    );

    let _ = std::fs::remove_file(config_path);
    let _ = std::fs::remove_file(timeline_path);
    let _ = std::fs::remove_dir_all(root_dir);
}

#[test]
fn failed_reconcile_event_is_recorded_only_after_a_forced_attempt_runs() {
    let root_dir = temp_ipc_path("diagnostics_failed_reconcile_root");
    let config_path = temp_ipc_path("diagnostics_failed_reconcile.config");
    let _ = std::fs::remove_dir_all(&root_dir);
    let _ = std::fs::remove_file(&config_path);

    let service = ServiceCore::with_folder_root_config_file(
        ServiceState::ready(SnapshotGeneration::new(38), vec!["C:\\".to_owned()], vec![]),
        ServiceLimits::default(),
        config_path.clone(),
    )
    .expect("service config loads");
    let identity = ClientIdentity::service();
    assert!(matches!(
        service.handle_request(
            identity.clone(),
            IpcRequest::FolderRootAdd {
                id: "offline".to_owned(),
                path: root_dir.to_string_lossy().to_string(),
            },
        ),
        IpcResponse::FolderRootChanged { .. }
    ));
    assert!(matches!(
        service.handle_request(
            identity.clone(),
            IpcRequest::FolderRootRemove {
                id: "offline".to_owned(),
            },
        ),
        IpcResponse::FolderRootRemoved { .. }
    ));

    assert_eq!(
        service
            .handle_request(
                identity.clone(),
                IpcRequest::FolderRootReconcile {
                    id: "offline".to_owned(),
                    force: false,
                },
            )
            .error_code(),
        Some(IpcErrorCode::PermissionDenied)
    );
    assert!(service.diagnostics_timeline().events().is_empty());

    assert!(matches!(
        service.handle_request(
            identity,
            IpcRequest::FolderRootReconcile {
                id: "offline".to_owned(),
                force: true,
            },
        ),
        IpcResponse::Error { .. }
    ));
    let events = service.diagnostics_timeline().events().to_vec();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].kind(), DiagnosticEventKind::ReconciliationFailed);

    let _ = std::fs::remove_file(config_path);
}

#[test]
fn diagnostic_root_registry_preserves_slots_across_restart_and_assigns_new_roots() {
    let config_path = temp_ipc_path("diagnostic_root_registry.config");
    let _ = std::fs::remove_file(&config_path);
    let state = ServiceState::ready(SnapshotGeneration::new(37), vec!["C:\\".to_owned()], vec![]);
    let service = ServiceCore::with_folder_root_config_file(
        state.clone(),
        ServiceLimits::default(),
        config_path.clone(),
    )
    .expect("service config loads");
    let identity = ClientIdentity::service();
    service.handle_request(
        identity.clone(),
        IpcRequest::FolderRootAdd {
            id: "docs".to_owned(),
            path: "D:/docs".to_owned(),
        },
    );
    service.record_watcher_failure("docs", DiagnosticReason::WatcherUnavailable, 20);
    let initial_timeline = service.diagnostics_timeline();
    let first_slot = match initial_timeline.events()[0].subject() {
        DiagnosticSubject::FolderRoot(root_id) => root_id,
        other => panic!("expected numeric folder-root subject, got {other:?}"),
    };

    let reloaded = ServiceCore::with_folder_root_config_file(
        state,
        ServiceLimits::default(),
        config_path.clone(),
    )
    .expect("service config reloads");
    reloaded.record_watcher_failure("docs", DiagnosticReason::WatcherUnavailable, 21);
    reloaded.handle_request(
        identity,
        IpcRequest::FolderRootAdd {
            id: "media".to_owned(),
            path: "E:/media".to_owned(),
        },
    );
    reloaded.record_watcher_failure("media", DiagnosticReason::WatcherUnavailable, 22);
    let events = reloaded.diagnostics_timeline().events().to_vec();
    let reloaded_docs_slot = match events[0].subject() {
        DiagnosticSubject::FolderRoot(root_id) => root_id,
        other => panic!("expected numeric folder-root subject, got {other:?}"),
    };
    let media_slot = match events[1].subject() {
        DiagnosticSubject::FolderRoot(root_id) => root_id,
        other => panic!("expected numeric folder-root subject, got {other:?}"),
    };
    assert_eq!(reloaded_docs_slot, first_slot);
    assert!(media_slot.slot() > first_slot.slot());

    let _ = std::fs::remove_file(config_path);
}

#[test]
fn diagnostic_root_registry_recovers_from_interrupted_atomic_replacement() {
    let config_path = temp_ipc_path("diagnostic_root_registry_atomic.config");
    let registry_path = config_path.with_extension("diagnostic-roots");
    let _ = std::fs::remove_file(&config_path);
    let _ = std::fs::remove_file(&registry_path);
    let state = ServiceState::ready(SnapshotGeneration::new(38), vec!["C:\\".to_owned()], vec![]);
    let service = ServiceCore::with_folder_root_config_file(
        state.clone(),
        ServiceLimits::default(),
        config_path.clone(),
    )
    .expect("service config loads");
    service.handle_request(
        ClientIdentity::service(),
        IpcRequest::FolderRootAdd {
            id: "docs".to_owned(),
            path: "D:/docs".to_owned(),
        },
    );
    service.record_watcher_failure("docs", DiagnosticReason::WatcherUnavailable, 30);
    let initial_timeline = service.diagnostics_timeline();
    let docs_slot = match initial_timeline.events()[0].subject() {
        DiagnosticSubject::FolderRoot(root_id) => root_id,
        other => panic!("expected numeric folder-root subject, got {other:?}"),
    };

    let temporary = registry_path.parent().unwrap().join(format!(
        ".{}.{}.0.tmp",
        registry_path.file_name().unwrap().to_string_lossy(),
        std::process::id()
    ));
    std::fs::write(&temporary, "interrupted replacement").unwrap();

    let reloaded = ServiceCore::with_folder_root_config_file(
        state,
        ServiceLimits::default(),
        config_path.clone(),
    )
    .expect("service recovers from interrupted registry replacement");
    assert!(!temporary.exists());
    reloaded.record_watcher_failure("docs", DiagnosticReason::WatcherUnavailable, 31);
    let reloaded_timeline = reloaded.diagnostics_timeline();
    let reloaded_slot = match reloaded_timeline.events()[0].subject() {
        DiagnosticSubject::FolderRoot(root_id) => root_id,
        other => panic!("expected numeric folder-root subject, got {other:?}"),
    };
    assert_eq!(reloaded_slot, docs_slot);

    let _ = std::fs::remove_file(config_path);
    let _ = std::fs::remove_file(registry_path);
}

#[test]
fn service_core_runs_search_against_phase03_query_engine() {
    let service = ServiceCore::new(ServiceState::ready(
        SnapshotGeneration::new(5),
        vec!["C:\\".to_owned()],
        vec![
            SearchDocument::new(
                ItemId::new(1),
                "C:/src/main.rs",
                "main.rs",
                ItemKind::File,
                100,
                20260703,
            ),
            SearchDocument::new(
                ItemId::new(2),
                "C:/src/draft.txt",
                "draft.txt",
                ItemKind::File,
                100,
                20260703,
            ),
        ],
    ));

    let response = service.handle_request(
        ClientIdentity::local_user("S-1-5-21-test"),
        IpcRequest::Search(SearchRequest {
            query: "src -draft ext:rs".to_owned(),
            page: PageSpec {
                offset: 0,
                limit: 10,
            },
            cancellation_id: Some("search-1".to_owned()),
        }),
    );

    assert_eq!(
        response,
        IpcResponse::Search {
            generation: SnapshotGeneration::new(5),
            rows: vec![SearchResultRow::new(ItemId::new(1), "C:/src/main.rs")],
            next_offset: None,
        }
    );
}

#[test]
fn service_core_enforces_limits_and_returns_structured_query_errors() {
    let service = ServiceCore::with_limits(
        ServiceState::ready(SnapshotGeneration::new(1), vec![], vec![]),
        ServiceLimits {
            max_query_bytes: 8,
            max_page_limit: 50,
            max_concurrent_requests: 1,
        },
    );

    let too_large = service.handle_request(
        ClientIdentity::local_user("S-1-5-21-test"),
        IpcRequest::Search(SearchRequest {
            query: "this query is too large".to_owned(),
            page: PageSpec {
                offset: 0,
                limit: 10,
            },
            cancellation_id: None,
        }),
    );
    assert_eq!(too_large.error_code(), Some(IpcErrorCode::RequestTooLarge));

    let invalid = service.handle_request(
        ClientIdentity::local_user("S-1-5-21-test"),
        IpcRequest::Search(SearchRequest {
            query: "size:abc".to_owned(),
            page: PageSpec {
                offset: 0,
                limit: 10,
            },
            cancellation_id: None,
        }),
    );
    assert_eq!(invalid.error_code(), Some(IpcErrorCode::InvalidQuery));
}

#[test]
fn service_core_cancellation_contract_is_explicit() {
    let service = ServiceCore::new(ServiceState::ready(
        SnapshotGeneration::new(1),
        vec![],
        ffinder_query_engine::synthetic_corpus("small"),
    ));

    service.handle_request(
        ClientIdentity::local_user("S-1-5-21-test"),
        IpcRequest::Search(SearchRequest {
            query: "file".to_owned(),
            page: PageSpec {
                offset: 0,
                limit: 10,
            },
            cancellation_id: Some("search-1".to_owned()),
        }),
    );

    let cancelled = service.handle_request(
        ClientIdentity::local_user("S-1-5-21-test"),
        IpcRequest::Cancel(CancelRequest {
            cancellation_id: "search-1".to_owned(),
        }),
    );

    assert_eq!(cancelled, IpcResponse::Cancelled);

    let missing = service.handle_request(
        ClientIdentity::local_user("S-1-5-21-test"),
        IpcRequest::Cancel(CancelRequest {
            cancellation_id: "missing".to_owned(),
        }),
    );

    assert_eq!(
        missing.error_code(),
        Some(IpcErrorCode::CancellationNotFound)
    );
}

#[test]
fn service_core_accepts_explicit_forced_rebuild_request() {
    let service = ServiceCore::new(ServiceState::ready(
        SnapshotGeneration::new(1),
        vec!["C:\\".to_owned()],
        vec![],
    ));

    let response = service.handle_request(
        ClientIdentity::local_user("S-1-5-21-test"),
        IpcRequest::Rebuild(RebuildRequest {
            target: "C:\\".to_owned(),
            force: true,
        }),
    );

    assert_eq!(
        response,
        IpcResponse::RebuildAccepted {
            target: "C:\\".to_owned()
        }
    );
}

#[test]
fn service_core_rejects_rebuild_without_force() {
    let service = ServiceCore::new(ServiceState::ready(
        SnapshotGeneration::new(1),
        vec!["C:\\".to_owned()],
        vec![],
    ));

    let response = service.handle_request(
        ClientIdentity::local_user("S-1-5-21-test"),
        IpcRequest::Rebuild(RebuildRequest {
            target: "C:\\".to_owned(),
            force: false,
        }),
    );

    assert_eq!(response.error_code(), Some(IpcErrorCode::PermissionDenied));
}

#[test]
fn shutdown_request_is_denied_by_default() {
    let service = ServiceCore::new(ServiceState::ready(
        SnapshotGeneration::new(1),
        vec!["C:\\".to_owned()],
        vec![],
    ));

    let response = service.handle_request(
        ClientIdentity::local_user("S-1-5-21-test"),
        IpcRequest::Shutdown,
    );

    assert_eq!(
        response,
        IpcResponse::Error {
            code: IpcErrorCode::PermissionDenied,
            message: "shutdown requires authorization".to_owned(),
        }
    );
}

#[test]
fn shutdown_policy_authorizes_owner_sid_and_rejects_others() {
    let policy = ShutdownPolicy::RequireOwnerSid("S-1-5-21-1-2-3-1001".to_string());
    assert!(policy.authorizes("S-1-5-21-1-2-3-1001", false));
    assert!(!policy.authorizes("S-1-5-21-9-9-9-1002", false));
    assert!(!policy.authorizes("S-1-5-21-9-9-9-1002", true));

    let admin_policy = ShutdownPolicy::RequireAdministrators;
    assert!(admin_policy.authorizes("S-1-5-21-1-2-3-1001", true));
    assert!(!admin_policy.authorizes("S-1-5-21-1-2-3-1001", false));

    assert!(!ShutdownPolicy::Deny.authorizes("S-1-5-21-1-2-3-1001", true));
}

#[test]
fn service_core_shutdown_respects_policy_and_flags_stop() {
    let service = ServiceCore::new(ServiceState::ready(
        SnapshotGeneration::new(1),
        vec!["C:\\".to_owned()],
        vec![],
    ));
    service.set_shutdown_policy(ShutdownPolicy::RequireOwnerSid(
        "S-1-5-21-1-2-3-1001".to_string(),
    ));

    let denied =
        service.handle_request_for_client("S-1-5-21-9-9-9-1002", false, IpcRequest::Shutdown);
    assert_eq!(
        denied,
        IpcResponse::Error {
            code: IpcErrorCode::PermissionDenied,
            message: "shutdown requires authorization".to_owned(),
        }
    );
    assert!(!service.shutdown_requested());

    let accepted =
        service.handle_request_for_client("S-1-5-21-1-2-3-1001", false, IpcRequest::Shutdown);
    assert_eq!(accepted, IpcResponse::ShutdownAccepted);
    assert!(service.shutdown_requested());
}

#[test]
fn service_core_shutdown_accepts_administrators_policy() {
    let service = ServiceCore::new(ServiceState::ready(
        SnapshotGeneration::new(1),
        vec!["C:\\".to_owned()],
        vec![],
    ));
    service.set_shutdown_policy(ShutdownPolicy::RequireAdministrators);

    let accepted =
        service.handle_request_for_client("S-1-5-21-1-2-3-1001", true, IpcRequest::Shutdown);
    assert_eq!(accepted, IpcResponse::ShutdownAccepted);
    assert!(service.shutdown_requested());
}

#[test]
fn handle_request_never_grants_admin_authorization() {
    let service = ServiceCore::new(ServiceState::ready(
        SnapshotGeneration::new(1),
        vec!["C:\\".to_owned()],
        vec![],
    ));
    service.set_shutdown_policy(ShutdownPolicy::RequireAdministrators);

    let response = service.handle_request(
        ClientIdentity::local_user("S-1-5-21-1-2-3-1001"),
        IpcRequest::Shutdown,
    );

    assert_eq!(
        response,
        IpcResponse::Error {
            code: IpcErrorCode::PermissionDenied,
            message: "shutdown requires authorization".to_owned(),
        }
    );
    assert!(!service.shutdown_requested());
}
