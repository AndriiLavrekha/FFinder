use ffinder_core_model::SnapshotGeneration;
use ffinder_ipc::{
    ClientIdentity, FolderRootFreshness, IndexingAction, IndexingStatus, IpcEnvelope, IpcErrorCode,
    IpcRequest, IpcResponse, PageSpec, RequestId, SearchRequest, ServiceCore, ServiceLimits,
    ServiceState, ShutdownPolicy,
};

fn send(service: &ServiceCore, request: IpcRequest) -> IpcResponse {
    service.handle_request(ClientIdentity::local_user("owner"), request)
}

#[test]
fn manual_pause_survives_restart_until_explicit_resume() {
    let temp = tempfile::tempdir().unwrap();
    let open = || {
        let service = ServiceCore::with_folder_root_config_file(
            ServiceState::ready(SnapshotGeneration::new(1), vec![], vec![]),
            ServiceLimits::default(),
            temp.path().join("settings"),
        )
        .unwrap();
        service.set_shutdown_policy(ShutdownPolicy::RequireOwnerSid("owner".into()));
        service
    };
    send(
        &open(),
        IpcRequest::Indexing(IndexingAction::PauseUntilResumed),
    );
    assert_eq!(
        send(&open(), IpcRequest::Indexing(IndexingAction::Status)),
        IpcResponse::Indexing(IndexingStatus::Manual)
    );
    send(&open(), IpcRequest::Indexing(IndexingAction::Resume));
    assert_eq!(
        send(&open(), IpcRequest::Indexing(IndexingAction::Status)),
        IpcResponse::Indexing(IndexingStatus::Running)
    );
}

#[test]
fn version_nine_index_controls_roundtrip_and_reject_bad_durations_and_old_tags() {
    let handshake = IpcEnvelope::request(
        RequestId::new(1),
        ClientIdentity::service(),
        IpcRequest::Negotiate {
            client_min_version: 9,
            client_max_version: 9,
        },
    );
    assert_eq!(handshake.version(), ffinder_ipc::MINIMUM_PROTOCOL_VERSION);
    assert_eq!(IpcEnvelope::decode(&handshake.encode()).unwrap(), handshake);
    let request =
        |request| IpcEnvelope::request(RequestId::new(1), ClientIdentity::service(), request);
    let response = |response| IpcEnvelope::response(RequestId::new(1), response);
    let check = |envelope: IpcEnvelope| {
        let mut bytes = envelope.encode();
        assert_eq!(bytes[0], 9);
        assert_eq!(IpcEnvelope::decode(&bytes).unwrap(), envelope);
        bytes[0] = 8;
        assert!(IpcEnvelope::decode(&bytes).is_err());
    };
    for action in [
        IndexingAction::Status,
        IndexingAction::Pause15,
        IndexingAction::Pause60,
        IndexingAction::PauseUntilResumed,
        IndexingAction::Resume,
    ] {
        check(request(IpcRequest::Indexing(action)));
    }
    for status in [
        IndexingStatus::Running,
        IndexingStatus::Until(86400),
        IndexingStatus::Manual,
    ] {
        check(response(IpcResponse::Indexing(status)));
    }
    let mut invalid = request(IpcRequest::Indexing(IndexingAction::Pause15)).encode();
    *invalid.last_mut().unwrap() = 99;
    assert!(IpcEnvelope::decode(&invalid).is_err());
    let rules = vec!["*.tmp".into(), "bin".into()];
    for exclusions in [None, Some(vec![]), Some(rules.clone())] {
        check(request(IpcRequest::FolderExclusions {
            id: "files".into(),
            exclusions,
        }));
    }
    check(response(IpcResponse::FolderExclusions {
        id: "files".into(),
        exclusions: rules,
    }));
    let mut old = request(IpcRequest::FolderRoots).encode();
    old[0] = 8;
    assert_eq!(IpcEnvelope::decode(&old).unwrap().version(), 8);
}

#[test]
fn paused_search_remains_available_and_only_owner_can_resume() {
    let restricted = ServiceCore::new(ServiceState::ready(
        SnapshotGeneration::new(1),
        vec![],
        vec![],
    ));
    restricted.set_shutdown_policy(ShutdownPolicy::RequireAdministrators);
    assert_eq!(
        restricted
            .handle_request_for_client("admin", true, IpcRequest::Indexing(IndexingAction::Pause15))
            .error_code(),
        Some(IpcErrorCode::PermissionDenied)
    );
    let service = ServiceCore::new(ServiceState::ready(
        SnapshotGeneration::new(1),
        vec![],
        vec![],
    ));
    service.set_shutdown_policy(ShutdownPolicy::RequireOwnerSid("owner".into()));
    send(
        &service,
        IpcRequest::FolderRootAdd {
            id: "files".into(),
            path: "C:/files".into(),
        },
    );
    assert_eq!(
        send(
            &service,
            IpcRequest::Indexing(IndexingAction::PauseUntilResumed)
        ),
        IpcResponse::Indexing(IndexingStatus::Manual)
    );
    let denied = service.handle_request_for_client(
        "outsider",
        true,
        IpcRequest::Indexing(IndexingAction::Resume),
    );
    assert_eq!(denied.error_code(), Some(IpcErrorCode::PermissionDenied));
    let IpcResponse::FolderRoots { roots } = send(&service, IpcRequest::FolderRoots) else {
        panic!()
    };
    assert_eq!(roots[0].freshness, FolderRootFreshness::Stale);
    assert!(roots[0].detail.as_ref().unwrap().contains("paused"));
    let search = IpcRequest::Search(SearchRequest {
        query: "files".into(),
        page: PageSpec {
            offset: 0,
            limit: 10,
        },
        sort: None,
        cancellation_id: None,
        preferred: vec![],
    });
    assert!(matches!(send(&service, search), IpcResponse::Search { .. }));
    assert_eq!(
        send(&service, IpcRequest::Indexing(IndexingAction::Resume)),
        IpcResponse::Indexing(IndexingStatus::Running)
    );
}

#[test]
fn editing_rules_validates_before_commit_reindexes_only_one_root_and_filters_history() {
    let temp = tempfile::tempdir().unwrap();
    let config = temp.path().join("settings");
    let paths = ["first", "second"].map(|name| temp.path().join(name));
    for dir in &paths {
        std::fs::create_dir(dir).unwrap();
        std::fs::write(dir.join("skip.tmp"), b"").unwrap();
    }
    let open = || {
        let service = ServiceCore::with_folder_root_config_file(
            ServiceState::ready(SnapshotGeneration::new(1), vec![], vec![]),
            ServiceLimits::default(),
            &config,
        )
        .unwrap();
        service.set_shutdown_policy(ShutdownPolicy::RequireOwnerSid("owner".into()));
        service
    };
    let service = open();
    let IpcResponse::FolderRoots { roots } = send(
        &service,
        IpcRequest::FolderSetup {
            paths: paths
                .iter()
                .map(|p| p.to_string_lossy().to_string())
                .collect(),
            exclusions: vec![],
        },
    ) else {
        panic!()
    };
    for root in &roots {
        send(
            &service,
            IpcRequest::FolderRootReconcile {
                id: root.id.clone(),
                force: true,
            },
        );
    }
    let id = roots[0].id.clone();
    let request = |exclusions| IpcRequest::FolderExclusions {
        id: id.clone(),
        exclusions,
    };
    let before = std::fs::read(&config).unwrap();
    for invalid in [
        "", "*.", "/outside", "bad/../x", "*.a*b", "bad:name", "?.tmp", "a\nb",
    ] {
        let bad = request(Some(vec!["valid".into(), invalid.into()]));
        assert_eq!(
            send(&service, bad).error_code(),
            Some(IpcErrorCode::InvalidQuery)
        );
        assert_eq!(std::fs::read(&config).unwrap(), before);
    }
    let rules = vec!["*.tmp".into(), "private".into(), "build/bin/".into()];
    assert_eq!(
        service
            .handle_request_for_client("other", true, request(Some(rules.clone())))
            .error_code(),
        Some(IpcErrorCode::PermissionDenied)
    );
    assert_eq!(std::fs::read(&config).unwrap(), before);
    let expected = IpcResponse::FolderExclusions {
        id: id.clone(),
        exclusions: rules.clone(),
    };
    assert_eq!(send(&service, request(Some(rules))), expected);
    assert_eq!(send(&open(), request(None)), expected);
    for path in [
        "skip.tmp",
        "private/sub/file",
        "build/bin/file",
        "SUBDIR~1/data",
        "../escape",
    ] {
        assert!(
            !service.allows_history_path(&id, &paths[0].join(path)),
            "{path}"
        );
    }
    assert!(service.allows_history_path(&id, &paths[0].join("removed.txt")));
    assert!(!service.allows_history_path(&id, &paths[1].join("outside")));
    assert!(service.allows_history_path(&roots[1].id, &paths[1].join("skip.tmp")));
    let IpcResponse::FilePage { rows, .. } = send(
        &service,
        IpcRequest::Search(SearchRequest {
            query: "".into(),
            page: PageSpec {
                offset: 0,
                limit: 10,
            },
            sort: None,
            cancellation_id: None,
            preferred: vec![],
        }),
    ) else {
        panic!()
    };
    assert_eq!(rows.len(), 1);
    assert!(rows[0].path().contains("/second/"));
}
