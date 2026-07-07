use std::path::PathBuf;

use ffinder_core_model::SnapshotGeneration;
use ffinder_daemon::{
    FolderWatcherEvent, FolderWatcherPollError, FolderWatcherPollLimits,
    ScriptedFolderWatcherRuntime, dispatch_folder_watcher_poll_once,
};
use ffinder_ipc::{
    ClientIdentity, FolderRootFreshness, FolderRootStatus, FolderRootWatchEventKind, IpcRequest,
    IpcResponse, ServiceCore, ServiceState,
};

#[test]
fn folder_watcher_runtime_dispatches_polled_events_through_service_core() {
    let service = ServiceCore::new(
        ServiceState::ready(SnapshotGeneration::new(40), vec![r"C:\".to_owned()], vec![])
            .with_folder_roots(vec![FolderRootStatus::fresh("docs-root", "D:/docs")]),
    );
    let mut runtime = ScriptedFolderWatcherRuntime::new(vec![vec![
        FolderWatcherEvent::new(
            "docs-root",
            FolderRootWatchEventKind::Created,
            PathBuf::from("D:/docs/new-report.txt"),
        ),
        FolderWatcherEvent::new(
            "docs-root",
            FolderRootWatchEventKind::Offline,
            PathBuf::from("D:/docs"),
        ),
    ]]);

    let report = dispatch_folder_watcher_poll_once(
        &mut runtime,
        &service,
        ClientIdentity::service(),
        FolderWatcherPollLimits::new(8),
    )
    .expect("watcher poll dispatches");

    assert_eq!(report.events_polled(), 2);
    assert_eq!(report.events_applied(), 2);
    assert_eq!(report.responses().len(), 2);
    assert_eq!(
        report.responses()[0],
        IpcResponse::FolderRootChanged {
            root: FolderRootStatus::stale(
                "docs-root",
                "D:/docs",
                "watch event observed; reconciliation required",
            ),
        }
    );
    assert_eq!(
        report.responses()[1],
        IpcResponse::FolderRootChanged {
            root: FolderRootStatus::offline(
                "docs-root",
                "D:/docs",
                "watcher reported folder root unavailable",
            ),
        }
    );

    let roots = service.handle_request(ClientIdentity::service(), IpcRequest::FolderRoots);
    let IpcResponse::FolderRoots { roots } = roots else {
        panic!("expected folder roots response");
    };
    assert_eq!(roots.len(), 1);
    assert_eq!(roots[0].freshness, FolderRootFreshness::Offline);
}

#[test]
fn folder_watcher_runtime_rejects_oversized_poll_without_mutating_service_state() {
    let service = ServiceCore::new(
        ServiceState::ready(SnapshotGeneration::new(41), vec![r"C:\".to_owned()], vec![])
            .with_folder_roots(vec![FolderRootStatus::fresh("docs-root", "D:/docs")]),
    );
    let mut runtime = ScriptedFolderWatcherRuntime::new(vec![vec![
        FolderWatcherEvent::new(
            "docs-root",
            FolderRootWatchEventKind::Created,
            PathBuf::from("D:/docs/one.txt"),
        ),
        FolderWatcherEvent::new(
            "docs-root",
            FolderRootWatchEventKind::Modified,
            PathBuf::from("D:/docs/two.txt"),
        ),
    ]]);

    let error = dispatch_folder_watcher_poll_once(
        &mut runtime,
        &service,
        ClientIdentity::service(),
        FolderWatcherPollLimits::new(1),
    )
    .expect_err("oversized poll is rejected");

    assert_eq!(
        error,
        FolderWatcherPollError::EventLimitExceeded {
            max_events_per_poll: 1,
            events_polled: 2,
        }
    );

    let roots = service.handle_request(ClientIdentity::service(), IpcRequest::FolderRoots);
    let IpcResponse::FolderRoots { roots } = roots else {
        panic!("expected folder roots response");
    };
    assert_eq!(roots[0].freshness, FolderRootFreshness::Fresh);
}
