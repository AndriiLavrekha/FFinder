use std::path::PathBuf;

use ffinder_service_host::{
    ServiceLifecycleAction, ServiceLifecycleError, plan_service_lifecycle_action,
};

#[test]
fn install_lifecycle_plan_records_service_name_and_paths() {
    let executable_path = PathBuf::from(r"C:\Program Files\FFinder\bin\ffinder-service-host.exe");
    let config_path = PathBuf::from(r"C:\ProgramData\FFinder\folder-roots.ffroots");

    let plan = plan_service_lifecycle_action(
        ServiceLifecycleAction::Install,
        executable_path.clone(),
        config_path.clone(),
    )
    .expect("install plan");

    assert_eq!(plan.action(), ServiceLifecycleAction::Install);
    assert_eq!(plan.service_name(), "FFinderService");
    assert_eq!(plan.executable_path(), &executable_path);
    assert_eq!(plan.config_path(), &config_path);
}

#[test]
fn uninstall_lifecycle_plan_keeps_paths_without_touching_scm() {
    let executable_path = PathBuf::from(r"C:\Program Files\FFinder\bin\ffinder-service-host.exe");
    let config_path = PathBuf::from(r"C:\ProgramData\FFinder\folder-roots.ffroots");

    let plan = plan_service_lifecycle_action(
        ServiceLifecycleAction::Uninstall,
        executable_path.clone(),
        config_path.clone(),
    )
    .expect("uninstall plan");

    assert_eq!(plan.action(), ServiceLifecycleAction::Uninstall);
    assert_eq!(plan.service_name(), "FFinderService");
    assert_eq!(plan.executable_path(), &executable_path);
    assert_eq!(plan.config_path(), &config_path);
}

#[test]
fn lifecycle_plan_rejects_relative_executable_path() {
    let error = plan_service_lifecycle_action(
        ServiceLifecycleAction::Install,
        PathBuf::from(r"bin\ffinder-service-host.exe"),
        PathBuf::from(r"C:\ProgramData\FFinder\folder-roots.ffroots"),
    )
    .unwrap_err();

    assert_eq!(error, ServiceLifecycleError::ExecutablePathMustBeAbsolute);
}

#[test]
fn lifecycle_plan_rejects_relative_config_path() {
    let error = plan_service_lifecycle_action(
        ServiceLifecycleAction::Install,
        PathBuf::from(r"C:\Program Files\FFinder\bin\ffinder-service-host.exe"),
        PathBuf::from(r"folder-roots.ffroots"),
    )
    .unwrap_err();

    assert_eq!(error, ServiceLifecycleError::ConfigPathMustBeAbsolute);
}

#[test]
fn install_plan_defaults_to_demand_start_and_carries_auto_start_mode() {
    let executable_path = PathBuf::from(r"C:\Program Files\FFinder\bin\ffinder.exe");
    let config_path = PathBuf::from(r"C:\ProgramData\FFinder\folder-roots.ffroots");

    let default_plan = plan_service_lifecycle_action(
        ServiceLifecycleAction::Install,
        executable_path.clone(),
        config_path.clone(),
    )
    .expect("default install plan");
    assert_eq!(
        default_plan.start_mode(),
        ffinder_service_host::ServiceStartMode::Demand
    );

    let auto_plan = ffinder_service_host::plan_service_lifecycle_action_with_start_mode(
        ServiceLifecycleAction::Install,
        executable_path,
        config_path,
        ffinder_service_host::ServiceStartMode::Auto,
    )
    .expect("auto-start install plan");
    assert_eq!(
        auto_plan.start_mode(),
        ffinder_service_host::ServiceStartMode::Auto
    );
}
