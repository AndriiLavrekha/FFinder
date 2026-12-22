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
fn scheduler_shares_the_budget_even_when_scans_fail_and_early_roots_are_due_again() {
    let service = ServiceCore::new(ServiceState::ready(
        SnapshotGeneration::new(1),
        vec![],
        vec![],
    ));
    for count in [5, 9] {
        let ids: Vec<_> = (0..count).map(|id| id.to_string()).collect();
        let mut scheduler = FolderReconciliationScheduler::new(ids.clone(), 1);
        for (tick, expected) in ids.chunks(4).enumerate() {
            let due = scheduler.next_due_roots(tick as u64, 4).unwrap();
            assert!(due.starts_with(expected));
            let report = scheduler
                .dispatch_due_reconciliations(
                    &service,
                    ClientIdentity::service(),
                    tick as u64,
                    FolderReconciliationTickLimits::new(4),
                )
                .unwrap();
            assert_eq!(report.roots_dispatched(), 4);
            assert!(
                report
                    .responses()
                    .iter()
                    .all(|r| matches!(r, IpcResponse::Error { .. }))
            );
        }
    }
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
