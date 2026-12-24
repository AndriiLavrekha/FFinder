use ffinder_core_model::{ItemId, ItemKind, SnapshotGeneration};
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
            sort: None,
            preferred: Vec::new(),
        }),
    );

    let IpcResponse::Search {
        generation,
        rows,
        next_offset,
        ..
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
            sort: None,
            preferred: Vec::new(),
        }),
    );
    assert_eq!(
        pre_reconcile,
        IpcResponse::Search {
            generation: SnapshotGeneration::new(31),
            rows: vec![],
            next_offset: None,
            corrected: None,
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
            sort: None,
            preferred: Vec::new(),
        }),
    );
    let IpcResponse::Search {
        generation,
        rows,
        next_offset,
        ..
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
            sort: None,
            preferred: Vec::new(),
        }),
    );

    assert_eq!(
        response,
        IpcResponse::Search {
            generation: SnapshotGeneration::new(5),
            rows: vec![
                SearchResultRow::new(ItemId::new(1), "C:/src/main.rs").with_metadata(
                    ItemKind::File,
                    100,
                    20260703
                )
            ],
            next_offset: None,
            corrected: None,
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
            sort: None,
            preferred: Vec::new(),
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
            sort: None,
            preferred: Vec::new(),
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
            sort: None,
            preferred: Vec::new(),
        }),
    );

    let cancelled = service.handle_request(
        ClientIdentity::local_user("S-1-5-21-test"),
        IpcRequest::Cancel(CancelRequest {
            cancellation_id: "search-1".to_owned(),
        }),
    );

    assert_eq!(
        cancelled.error_code(),
        Some(IpcErrorCode::CancellationNotFound)
    );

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

#[test]
fn failed_config_replacements_leave_add_and_remove_retryable() {
    let path = temp_ipc_path("retry.config");
    let load = || {
        ServiceCore::with_folder_root_config_file(
            ServiceState::ready(SnapshotGeneration::new(1), vec![], vec![]),
            ServiceLimits::default(),
            path.clone(),
        )
        .unwrap()
    };
    let service = load();
    let send = |request| service.handle_request(ClientIdentity::service(), request);
    let add = |id: &str| IpcRequest::FolderRootAdd {
        id: id.into(),
        path: format!("D:/folders/{id}"),
    };
    std::fs::create_dir(&path).unwrap();
    assert_eq!(
        send(add("docs")).error_code(),
        Some(IpcErrorCode::PermissionDenied)
    );
    std::fs::remove_dir(&path).unwrap();
    assert!(service.folder_root_paths().is_empty());
    assert!(matches!(
        send(add("docs")),
        IpcResponse::FolderRootChanged { .. }
    ));
    let saved = path.with_extension("saved");
    std::fs::rename(&path, &saved).unwrap();
    std::fs::create_dir(&path).unwrap();
    let remove = IpcRequest::FolderRootRemove { id: "docs".into() };
    assert_eq!(
        send(remove.clone()).error_code(),
        Some(IpcErrorCode::PermissionDenied)
    );
    std::fs::remove_dir(&path).unwrap();
    std::fs::rename(&saved, &path).unwrap();
    assert_eq!(service.folder_root_paths(), load().folder_root_paths());
    assert!(matches!(
        send(add("other")),
        IpcResponse::FolderRootChanged { .. }
    ));
    assert_eq!(load().folder_root_paths().len(), 2);
    assert!(matches!(
        send(remove),
        IpcResponse::FolderRootRemoved { .. }
    ));
    assert_eq!(load().folder_root_paths().len(), 1);
    std::fs::remove_file(path).unwrap();
}

#[cfg(windows)]
#[test]
fn rejects_ambiguous_folder_roots_before_persisting_them() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("roots");
    let service = ServiceCore::with_folder_root_config_file(
        ServiceState::ready(SnapshotGeneration::new(1), vec![], vec![]),
        ServiceLimits::default(),
        file.clone(),
    )
    .unwrap();
    for path in [
        "",
        "relative",
        "C:drive-relative",
        r"\current-drive",
        "C:/bad\0path",
        r"\\.\PhysicalDrive0",
    ] {
        let response = service.handle_request(
            ClientIdentity::service(),
            IpcRequest::FolderRootAdd {
                id: "docs".into(),
                path: path.into(),
            },
        );
        assert_eq!(
            response.error_code(),
            Some(IpcErrorCode::InvalidQuery),
            "{path:?}"
        );
    }
    assert!(service.folder_root_paths().is_empty());
    assert!(!file.exists());
}

#[cfg(windows)]
#[test]
fn invalid_saved_path_stays_removable_without_being_watched_or_scanned() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("roots");
    std::fs::write(&file, "ffinder-folder-roots-v1\nroot\told\trelative\nend\n").unwrap();
    let service = ServiceCore::with_folder_root_config_file(
        ServiceState::ready(SnapshotGeneration::new(1), vec![], vec![]),
        ServiceLimits::default(),
        file.clone(),
    )
    .unwrap();
    let send = |req| service.handle_request(ClientIdentity::service(), req);
    assert!(service.folder_root_paths().is_empty());
    let IpcResponse::FolderRoots { roots } = send(IpcRequest::FolderRoots) else {
        panic!("missing roots")
    };
    assert_eq!(roots[0].freshness, FolderRootFreshness::Offline);
    assert_eq!(
        send(IpcRequest::FolderRootReconcile {
            id: "old".into(),
            force: true
        })
        .error_code(),
        Some(IpcErrorCode::InvalidQuery)
    );
    assert!(matches!(
        send(IpcRequest::FolderRootRemove { id: "old".into() }),
        IpcResponse::FolderRootRemoved { .. }
    ));
    assert!(!std::fs::read_to_string(file).unwrap().contains("relative"));
}

#[test]
fn zero_page_size_cannot_produce_a_nonadvancing_offset() {
    let service = ServiceCore::new(ServiceState::ready(
        SnapshotGeneration::new(1),
        vec![],
        vec![],
    ));
    let response = service.handle_request(
        ClientIdentity::service(),
        IpcRequest::Search(SearchRequest {
            query: "test".into(),
            page: PageSpec {
                offset: 0,
                limit: 0,
            },
            cancellation_id: None,
            sort: None,
            preferred: Vec::new(),
        }),
    );
    assert_eq!(response.error_code(), Some(IpcErrorCode::PageLimitExceeded));
}

#[test]
fn added_locations_must_not_overlap() {
    let path = temp_ipc_path("overlap.config");
    let _ = std::fs::remove_file(&path);
    let state = || ServiceState::ready(SnapshotGeneration::new(1), vec![], vec![]);
    let saved =
        ServiceCore::with_folder_root_config_file(state(), ServiceLimits::default(), path.clone());
    for service in [ServiceCore::new(state()), saved.unwrap()] {
        let add = |id: &str, path: &str| {
            let (id, path) = (id.into(), path.into());
            let request = IpcRequest::FolderRootAdd { id, path };
            service.handle_request(ClientIdentity::service(), request)
        };
        assert_eq!(add("a", "D:/shared/docs").error_code(), None);
        for path in ["d:\\Shared\\docs", "D:/shared", "D:/shared/docs/new"] {
            let answer = add("b", path);
            assert_eq!(answer.error_code(), Some(IpcErrorCode::InvalidQuery));
        }
        assert_eq!(add("b", "D:/shared/docs 2").error_code(), None);
    }
    std::fs::remove_file(path).unwrap();
}
