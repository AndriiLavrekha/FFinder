use std::{cell::RefCell, path::PathBuf};

use ffinder_service_host::{
    ServiceLifecycleAction, ServiceLifecycleFailure, ServiceLifecycleRemediation, ServiceManager,
    ServiceManagerError, execute_service_lifecycle, plan_service_lifecycle_action_with_start_mode,
};

#[derive(Default)]
struct RecordingManager {
    calls: RefCell<Vec<ServiceLifecycleAction>>,
    start_error: Option<ServiceManagerError>,
}

impl RecordingManager {
    fn with_start_error(error: ServiceManagerError) -> Self {
        Self {
            calls: RefCell::new(Vec::new()),
            start_error: Some(error),
        }
    }

    fn calls(&self) -> Vec<ServiceLifecycleAction> {
        self.calls.borrow().clone()
    }
}

impl ServiceManager for RecordingManager {
    fn install(
        &self,
        _plan: &ffinder_service_host::ServiceLifecyclePlan,
    ) -> Result<(), ServiceManagerError> {
        self.calls
            .borrow_mut()
            .push(ServiceLifecycleAction::Install);
        Ok(())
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
