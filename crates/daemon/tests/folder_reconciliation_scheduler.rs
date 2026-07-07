use std::path::PathBuf;

use ffinder_core_model::SnapshotGeneration;
use ffinder_daemon::{
    FolderReconciliationError, FolderReconciliationScheduler, FolderReconciliationTickLimits,
};
use ffinder_ipc::{
    ClientIdentity, FolderRootStatus, IpcRequest, IpcResponse, ServiceCore, ServiceLimits,
    ServiceState,
};

#[test]
fn reconciliation_scheduler_dispatches_due_roots_through_service_core_with_force() {
    let root_dir = unique_test_root("reconciliation_scheduler_dispatches");
    let config_path = unique_test_root("reconciliation_scheduler_dispatches_config.ffroots");
    let _ = std::fs::remove_dir_all(&root_dir);
    let _ = std::fs::remove_file(&config_path);
    std::fs::create_dir_all(&root_dir).unwrap();
    std::fs::write(root_dir.join("report.txt"), "content").unwrap();

    let service = ServiceCore::with_folder_root_config_file(
        ServiceState::ready(SnapshotGeneration::new(50), vec![r"C:\".to_owned()], vec![]),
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

    let mut scheduler = FolderReconciliationScheduler::new(vec!["docs-root".to_owned()], 10);
    assert_eq!(scheduler.next_due_roots(0, 4).unwrap(), vec!["docs-root"]);

    let report = scheduler
        .dispatch_due_reconciliations(
            &service,
            identity,
            0,
            FolderReconciliationTickLimits::new(4),
        )
        .expect("due root dispatches");

    assert_eq!(report.roots_considered(), 1);
    assert_eq!(report.roots_dispatched(), 1);
    assert_eq!(report.responses().len(), 1);
    assert_eq!(
        report.responses()[0],
        IpcResponse::FolderRootReconciled {
            root: FolderRootStatus::stale(
                "docs-root",
                root_dir.to_string_lossy(),
                "reconciliation completed; stale until watcher baseline is active",
            ),
            generation: SnapshotGeneration::new(51),
            indexed_entries: 1,
        }
    );
    assert_eq!(
        scheduler.next_due_roots(9, 4).unwrap(),
        Vec::<String>::new()
    );
    assert_eq!(scheduler.next_due_roots(10, 4).unwrap(), vec!["docs-root"]);

    let _ = std::fs::remove_file(config_path);
    let _ = std::fs::remove_dir_all(root_dir);
}

#[test]
fn reconciliation_scheduler_enforces_tick_limit_without_dispatching_unbounded_work() {
    let service = ServiceCore::new(
        ServiceState::ready(SnapshotGeneration::new(60), vec![r"C:\".to_owned()], vec![])
            .with_folder_roots(vec![
                FolderRootStatus::stale("one", "D:/one", "scan required"),
                FolderRootStatus::stale("two", "D:/two", "scan required"),
            ]),
    );
    let mut scheduler =
        FolderReconciliationScheduler::new(vec!["one".to_owned(), "two".to_owned()], 10);

    let error = scheduler
        .dispatch_due_reconciliations(
            &service,
            ClientIdentity::service(),
            0,
            FolderReconciliationTickLimits::new(1),
        )
        .expect_err("oversized due set is rejected");

    assert_eq!(
        error,
        FolderReconciliationError::DueRootLimitExceeded {
            max_roots_per_tick: 1,
            due_roots: 2,
        }
    );
    assert_eq!(scheduler.next_due_roots(0, 4).unwrap(), vec!["one", "two"]);
}

#[test]
fn reconciliation_scheduler_rejects_zero_interval_or_tick_limit() {
    assert_eq!(
        FolderReconciliationScheduler::try_new(vec!["docs-root".to_owned()], 0).unwrap_err(),
        FolderReconciliationError::InvalidLimit {
            name: "interval_ticks",
            value: 0,
        }
    );

    let scheduler = FolderReconciliationScheduler::new(vec!["docs-root".to_owned()], 10);
    assert_eq!(
        scheduler.next_due_roots(0, 0).unwrap_err(),
        FolderReconciliationError::InvalidLimit {
            name: "max_roots_per_tick",
            value: 0,
        }
    );
}

fn unique_test_root(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("{name}-{}", std::process::id()))
}
