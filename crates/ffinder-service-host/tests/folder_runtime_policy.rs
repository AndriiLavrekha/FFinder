use ffinder_service_host::{
    FolderRuntimeStartupError, FolderRuntimeStartupMode, FolderWatcherExecutionModel,
    plan_folder_runtime_startup,
};

#[test]
fn default_folder_runtime_startup_is_disabled_even_with_a_synchronous_watcher() {
    let plan = plan_folder_runtime_startup(
        FolderRuntimeStartupMode::default(),
        FolderWatcherExecutionModel::Synchronous,
        1,
    )
    .expect("disabled policy remains valid");

    assert_eq!(plan.mode(), FolderRuntimeStartupMode::Disabled);
    assert!(!plan.starts_watcher_automatically());
    assert!(!plan.starts_scheduler_automatically());
}

#[test]
fn injected_folder_runtime_ticks_do_not_start_a_runtime_automatically() {
    let plan = plan_folder_runtime_startup(
        FolderRuntimeStartupMode::InjectedTickOnly,
        FolderWatcherExecutionModel::Synchronous,
        1,
    )
    .expect("injected ticks remain a caller-owned integration");

    assert!(!plan.starts_watcher_automatically());
    assert!(!plan.starts_scheduler_automatically());
}

#[test]
fn autonomous_folder_runtime_rejects_a_synchronous_watcher() {
    let error = plan_folder_runtime_startup(
        FolderRuntimeStartupMode::Autonomous,
        FolderWatcherExecutionModel::Synchronous,
        1,
    )
    .expect_err("synchronous watcher must not run autonomously");

    assert_eq!(
        error,
        FolderRuntimeStartupError::SynchronousWatcherCannotRunAutonomously
    );
}

#[test]
fn autonomous_folder_runtime_requires_a_nonblocking_watcher() {
    let error = plan_folder_runtime_startup(
        FolderRuntimeStartupMode::Autonomous,
        FolderWatcherExecutionModel::Unavailable,
        1,
    )
    .expect_err("autonomous runtime requires a nonblocking watcher");

    assert_eq!(error, FolderRuntimeStartupError::NonblockingWatcherRequired);
}

#[test]
fn autonomous_folder_runtime_requires_a_configured_root() {
    let error = plan_folder_runtime_startup(
        FolderRuntimeStartupMode::Autonomous,
        FolderWatcherExecutionModel::Nonblocking,
        0,
    )
    .expect_err("autonomous runtime needs at least one root");

    assert_eq!(error, FolderRuntimeStartupError::NoConfiguredRoots);
}

#[test]
fn autonomous_folder_runtime_starts_nonblocking_watcher_and_scheduler_for_configured_roots() {
    let plan = plan_folder_runtime_startup(
        FolderRuntimeStartupMode::Autonomous,
        FolderWatcherExecutionModel::Nonblocking,
        2,
    )
    .expect("nonblocking watcher can run autonomously");

    assert!(plan.starts_watcher_automatically());
    assert!(plan.starts_scheduler_automatically());
}
