use ffinder_core_model::SnapshotGeneration;
use ffinder_daemon::{
    FolderReconciliationScheduler, FolderReconciliationTickLimits, FolderWatcherEvent,
    FolderWatcherPollLimits, ScriptedFolderWatcherRuntime,
};
use ffinder_ipc::{
    ClientIdentity, FolderRootWatchEventKind, IpcRequest, ServiceCore, ServiceLimits, ServiceState,
};
use ffinder_service_host::{FolderRuntimeTickLimits, run_folder_runtime_tick};

#[test]
fn service_host_runtime_tick_dispatches_watcher_and_scheduler_through_service_core() {
    let unique = format!("service-host-folder-runtime-{}", std::process::id());
    let root_dir = std::env::temp_dir().join(&unique);
    let config_path = std::env::temp_dir().join(format!("{unique}.ffroots"));
    let _ = std::fs::remove_dir_all(&root_dir);
    let _ = std::fs::remove_file(&config_path);
    std::fs::create_dir_all(&root_dir).unwrap();
    std::fs::write(root_dir.join("new-report.txt"), "new").unwrap();

    let service = ServiceCore::with_folder_root_config_file(
        ServiceState::ready(SnapshotGeneration::new(1), vec![r"C:\".to_owned()], vec![]),
        ServiceLimits::default(),
        config_path.clone(),
    )
    .expect("service config loads");
    service.handle_request(
        ClientIdentity::service(),
        IpcRequest::FolderRootAdd {
            id: "docs-root".to_owned(),
            path: root_dir.to_string_lossy().to_string(),
        },
    );
    let mut watcher = ScriptedFolderWatcherRuntime::new(vec![vec![FolderWatcherEvent::new(
        "docs-root",
        FolderRootWatchEventKind::Created,
        root_dir.join("new-report.txt"),
    )]]);
    let mut scheduler = FolderReconciliationScheduler::new(vec!["docs-root".to_owned()], 10);

    let report = run_folder_runtime_tick(
        &service,
        ClientIdentity::service(),
        Some(&mut watcher),
        Some(&mut scheduler),
        0,
        FolderRuntimeTickLimits::new(
            FolderWatcherPollLimits::new(8),
            FolderReconciliationTickLimits::new(8),
        ),
    )
    .expect("runtime tick dispatches");

    assert_eq!(report.watcher().unwrap().events_applied(), 1);
    assert_eq!(report.reconciliation().unwrap().roots_dispatched(), 1);
    assert_eq!(
        scheduler.next_due_roots(9, 8).unwrap(),
        Vec::<String>::new()
    );
    assert_eq!(
        scheduler.next_due_roots(10, 8).unwrap(),
        vec!["docs-root".to_owned()]
    );

    let _ = std::fs::remove_file(config_path);
    let _ = std::fs::remove_dir_all(root_dir);
}

#[test]
fn service_host_runtime_tick_can_run_scheduler_without_watcher() {
    let service = ServiceCore::new(ServiceState::ready(
        SnapshotGeneration::new(2),
        vec![r"C:\".to_owned()],
        vec![],
    ));
    let mut scheduler = FolderReconciliationScheduler::new(vec!["missing-root".to_owned()], 10);

    let report = run_folder_runtime_tick::<ScriptedFolderWatcherRuntime>(
        &service,
        ClientIdentity::service(),
        None,
        Some(&mut scheduler),
        0,
        FolderRuntimeTickLimits::new(
            FolderWatcherPollLimits::new(8),
            FolderReconciliationTickLimits::new(8),
        ),
    )
    .expect("scheduler-only runtime tick dispatches");

    assert!(report.watcher().is_none());
    assert_eq!(report.reconciliation().unwrap().roots_dispatched(), 1);
}
