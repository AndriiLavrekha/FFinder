use ffinder_service_host::{WindowsServiceRuntimeState, windows_service_status_for_state};

#[test]
fn windows_service_running_status_accepts_stop_control() {
    let status = windows_service_status_for_state(WindowsServiceRuntimeState::Running);

    assert_eq!(status.state(), WindowsServiceRuntimeState::Running);
    assert!(status.accepts_stop());
    assert_eq!(status.checkpoint(), 0);
}

#[test]
fn windows_service_pending_and_stopped_statuses_do_not_accept_stop_control() {
    for state in [
        WindowsServiceRuntimeState::StartPending,
        WindowsServiceRuntimeState::StopPending,
        WindowsServiceRuntimeState::Stopped,
    ] {
        let status = windows_service_status_for_state(state);

        assert_eq!(status.state(), state);
        assert!(!status.accepts_stop());
    }
}
