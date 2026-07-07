use std::path::PathBuf;

use ffinder_service_host::{
    ServiceLifecycleAction, ServiceManager, ServiceManagerError, WindowsServiceManager,
    plan_service_lifecycle_action,
};

#[test]
fn windows_service_manager_builds_quoted_service_binary_path() {
    let executable_path = PathBuf::from(r"C:\Program Files\FFinder\bin\ffinder-service-host.exe");
    let config_path = PathBuf::from(r"C:\ProgramData\FFinder\folder-roots.ffroots");
    let plan = plan_service_lifecycle_action(
        ServiceLifecycleAction::Install,
        executable_path,
        config_path,
    )
    .expect("install plan");

    let binary_path = WindowsServiceManager::service_binary_path(&plan);

    assert_eq!(
        binary_path,
        r#""C:\Program Files\FFinder\bin\ffinder-service-host.exe" --windows-service --folder-root-config "C:\ProgramData\FFinder\folder-roots.ffroots""#
    );
}

#[test]
fn windows_service_manager_maps_win32_errors_with_operation_name() {
    let error = WindowsServiceManager::map_win32_error("OpenSCManagerW", 5);

    assert_eq!(
        error,
        ServiceManagerError::Win32 {
            operation: "OpenSCManagerW",
            code: 5,
        }
    );
}

#[test]
fn windows_service_manager_rejects_wrong_plan_action_before_scm_call() {
    let plan = plan_service_lifecycle_action(
        ServiceLifecycleAction::Start,
        PathBuf::from(r"C:\Program Files\FFinder\bin\ffinder-service-host.exe"),
        PathBuf::from(r"C:\ProgramData\FFinder\folder-roots.ffroots"),
    )
    .expect("start plan");

    let error = WindowsServiceManager::validate_plan_action(&plan, ServiceLifecycleAction::Install)
        .unwrap_err();

    assert_eq!(
        error,
        ServiceManagerError::WrongLifecycleAction {
            expected: ServiceLifecycleAction::Install,
            actual: ServiceLifecycleAction::Start,
        }
    );
}

#[test]
#[ignore = "manual elevated SCM smoke test; installs and removes the Windows service"]
fn live_windows_service_manager_install_uninstall_smoke() {
    let manager = WindowsServiceManager::new();
    let plan = plan_service_lifecycle_action(
        ServiceLifecycleAction::Install,
        PathBuf::from(r"C:\Program Files\FFinder\bin\ffinder-service-host.exe"),
        PathBuf::from(r"C:\ProgramData\FFinder\folder-roots.ffroots"),
    )
    .expect("install plan");

    manager.install(&plan).expect("install service");
    manager
        .uninstall(plan.service_name())
        .expect("uninstall service");
}
