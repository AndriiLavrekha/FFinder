use std::{cell::RefCell, path::PathBuf};

use ffinder_service_host::{
    ServiceLifecycleAction, ServiceLifecycleFailure, ServiceLifecycleRemediation, ServiceManager,
    ServiceManagerError, ServiceStartMode, execute_service_lifecycle, lifecycle_failure_exit_code,
    plan_service_lifecycle_action_with_start_mode,
};

#[derive(Default)]
struct RecordingManager {
    calls: RefCell<Vec<ServiceLifecycleAction>>,
    installed_start_modes: RefCell<Vec<ServiceStartMode>>,
    install_error: Option<ServiceManagerError>,
    start_error: Option<ServiceManagerError>,
}

impl RecordingManager {
    fn with_start_error(error: ServiceManagerError) -> Self {
        Self {
            calls: RefCell::new(Vec::new()),
            installed_start_modes: RefCell::new(Vec::new()),
            install_error: None,
            start_error: Some(error),
        }
    }

    fn with_install_error(error: ServiceManagerError) -> Self {
        Self {
            calls: RefCell::new(Vec::new()),
            installed_start_modes: RefCell::new(Vec::new()),
            install_error: Some(error),
            start_error: None,
        }
    }

    fn calls(&self) -> Vec<ServiceLifecycleAction> {
        self.calls.borrow().clone()
    }

    fn installed_start_modes(&self) -> Vec<ServiceStartMode> {
        self.installed_start_modes.borrow().clone()
    }
}

impl ServiceManager for RecordingManager {
    fn install(
        &self,
        plan: &ffinder_service_host::ServiceLifecyclePlan,
    ) -> Result<(), ServiceManagerError> {
        self.calls
            .borrow_mut()
            .push(ServiceLifecycleAction::Install);
        self.installed_start_modes
            .borrow_mut()
            .push(plan.start_mode());
        match &self.install_error {
            Some(error) => Err(error.clone()),
            None => Ok(()),
        }
    }

    fn start(&self, _service_name: &str) -> Result<(), ServiceManagerError> {
        self.calls.borrow_mut().push(ServiceLifecycleAction::Start);
        match &self.start_error {
            Some(error) => Err(error.clone()),
            None => Ok(()),
        }
    }

    fn stop(&self, _service_name: &str) -> Result<(), ServiceManagerError> {
        self.calls.borrow_mut().push(ServiceLifecycleAction::Stop);
        Ok(())
    }

    fn uninstall(&self, _service_name: &str) -> Result<(), ServiceManagerError> {
        self.calls
            .borrow_mut()
            .push(ServiceLifecycleAction::Uninstall);
        Ok(())
    }
}

fn plan(
    action: ServiceLifecycleAction,
    start_mode: ffinder_service_host::ServiceStartMode,
) -> ffinder_service_host::ServiceLifecyclePlan {
    plan_service_lifecycle_action_with_start_mode(
        action,
        PathBuf::from(r"C:\Program Files\FFinder\ffinder.exe"),
        PathBuf::from(r"C:\ProgramData\FFinder\folder-roots.ffroots"),
        start_mode,
    )
    .expect("absolute lifecycle plan")
}

#[test]
fn starts_an_existing_stopped_service_without_reinstalling_it() {
    let manager = RecordingManager::default();

    execute_service_lifecycle(
        &manager,
        &plan(ServiceLifecycleAction::Start, Default::default()),
    )
    .expect("the existing stopped service starts");

    assert_eq!(manager.calls(), vec![ServiceLifecycleAction::Start]);
}

#[test]
fn reports_a_failed_start_with_typed_diagnostics_and_recovery_guidance() {
    let manager = RecordingManager::with_start_error(ServiceManagerError::Win32 {
        operation: "StartServiceW",
        code: 1053,
    });

    let failure = execute_service_lifecycle(
        &manager,
        &plan(ServiceLifecycleAction::Start, Default::default()),
    )
    .expect_err("start failure is reported");

    assert_eq!(
        failure,
        ServiceLifecycleFailure {
            action: ServiceLifecycleAction::Start,
            service_name: "FFinderService".to_owned(),
            error: ServiceManagerError::Win32 {
                operation: "StartServiceW",
                code: 1053,
            },
            remediation: ServiceLifecycleRemediation::InspectServiceConfiguration,
        }
    );
    assert_eq!(manager.calls(), vec![ServiceLifecycleAction::Start]);
}

#[test]
fn maps_lifecycle_failures_to_stable_cli_exit_codes_and_actionable_text() {
    let denied = ServiceLifecycleFailure::from_manager_error(
        ServiceLifecycleAction::Install,
        "FFinderService",
        ServiceManagerError::Win32 {
            operation: "CreateServiceW",
            code: 5,
        },
    );
    let failed_start = ServiceLifecycleFailure::from_manager_error(
        ServiceLifecycleAction::Start,
        "FFinderService",
        ServiceManagerError::Win32 {
            operation: "StartServiceW",
            code: 1053,
        },
    );

    assert_eq!(lifecycle_failure_exit_code(&denied), 6);
    assert_eq!(lifecycle_failure_exit_code(&failed_start), 1);
    assert!(
        failed_start
            .to_string()
            .contains("inspect the service executable")
    );
}

#[test]
fn failed_registration_does_not_start_uninstall_or_replace_a_service() {
    let manager = RecordingManager::with_install_error(ServiceManagerError::Win32 {
        operation: "CreateServiceW",
        code: 123,
    });

    execute_service_lifecycle(
        &manager,
        &plan(ServiceLifecycleAction::Install, ServiceStartMode::Demand),
    )
    .expect_err("failed registration is reported without compensation");

    assert_eq!(manager.calls(), vec![ServiceLifecycleAction::Install]);
}

#[test]
fn registers_auto_start_without_starting_the_service() {
    let manager = RecordingManager::default();
    let plan = plan(
        ServiceLifecycleAction::Install,
        ffinder_service_host::ServiceStartMode::Auto,
    );

    execute_service_lifecycle(&manager, &plan).expect("auto-start registration succeeds");

    assert_eq!(
        plan.start_mode(),
        ffinder_service_host::ServiceStartMode::Auto
    );
    assert_eq!(manager.calls(), vec![ServiceLifecycleAction::Install]);
    assert_eq!(
        manager.installed_start_modes(),
        vec![ServiceStartMode::Auto]
    );
}

#[test]
fn uninstalls_a_service_after_an_earlier_start_failure() {
    let manager = RecordingManager::with_start_error(ServiceManagerError::Win32 {
        operation: "StartServiceW",
        code: 1053,
    });

    execute_service_lifecycle(
        &manager,
        &plan(ServiceLifecycleAction::Start, Default::default()),
    )
    .expect_err("the first start attempt fails");
    execute_service_lifecycle(
        &manager,
        &plan(ServiceLifecycleAction::Uninstall, Default::default()),
    )
    .expect("the service registration can be removed after failed start");

    assert_eq!(
        manager.calls(),
        vec![
            ServiceLifecycleAction::Start,
            ServiceLifecycleAction::Uninstall
        ]
    );
}
