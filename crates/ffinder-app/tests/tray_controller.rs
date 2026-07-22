use std::time::Duration;

use ffinder_app::tray::{ServiceState, TrayAction, TrayController, TrayEvent, TrayMenuItem};

#[test]
fn menu_reflects_service_state() {
    let mut controller = TrayController::new();
    controller.observe_service_state(ServiceState::Running { generation: 4 });
    let menu = controller.menu();
    assert!(menu.contains(&TrayMenuItem::ShowHud));
    assert!(menu.contains(&TrayMenuItem::ShutDownServer));
    assert!(!menu.contains(&TrayMenuItem::StartService));

    controller.observe_service_state(ServiceState::Unavailable);
    assert!(controller.menu().contains(&TrayMenuItem::StartService));
}

#[test]
fn hud_close_hides_but_never_exits() {
    let mut controller = TrayController::new();
    let actions = controller.handle_event(TrayEvent::HudCloseRequested);
    assert_eq!(actions, vec![TrayAction::HideHud]);
}

#[test]
fn supervision_restarts_portable_child_with_bounded_backoff() {
    let mut controller = TrayController::new_portable();
    let first = controller.handle_event(TrayEvent::ChildServiceExited);
    assert_eq!(
        first,
        vec![TrayAction::SpawnServiceAfter(Duration::from_secs(1))]
    );
    let second = controller.handle_event(TrayEvent::ChildServiceExited);
    assert_eq!(
        second,
        vec![TrayAction::SpawnServiceAfter(Duration::from_secs(2))]
    );
    for _ in 0..10 {
        controller.handle_event(TrayEvent::ChildServiceExited);
    }
    let capped = controller.handle_event(TrayEvent::ChildServiceExited);
    assert_eq!(
        capped,
        vec![TrayAction::SpawnServiceAfter(Duration::from_secs(60))]
    );

    // A successful status poll resets the backoff.
    controller.handle_event(TrayEvent::StatusPollCompleted(ServiceState::Running {
        generation: 1,
    }));
    let reset = controller.handle_event(TrayEvent::ChildServiceExited);
    assert_eq!(
        reset,
        vec![TrayAction::SpawnServiceAfter(Duration::from_secs(1))]
    );
}

#[test]
fn shutdown_in_installed_mode_elevates_and_in_portable_mode_sends_ipc() {
    let mut installed = TrayController::new_installed();
    assert_eq!(
        installed.handle_event(TrayEvent::MenuSelected(TrayMenuItem::ShutDownServer)),
        vec![TrayAction::RunElevatedAdminShutdown]
    );
    let mut portable = TrayController::new_portable();
    assert_eq!(
        portable.handle_event(TrayEvent::MenuSelected(TrayMenuItem::ShutDownServer)),
        vec![TrayAction::SendIpcShutdown]
    );
}

#[test]
fn icon_click_and_menu_actions_map_to_expected_tray_actions() {
    let mut controller = TrayController::new();
    assert_eq!(
        controller.handle_event(TrayEvent::IconClicked),
        vec![TrayAction::ShowHud]
    );
    assert_eq!(
        controller.handle_event(TrayEvent::MenuSelected(TrayMenuItem::ShowHud)),
        vec![TrayAction::ShowHud]
    );
    assert_eq!(
        controller.handle_event(TrayEvent::MenuSelected(TrayMenuItem::HideHud)),
        vec![TrayAction::HideHud]
    );
    assert_eq!(
        controller.handle_event(TrayEvent::MenuSelected(TrayMenuItem::RefreshReconnect)),
        vec![TrayAction::PollStatus]
    );
    assert_eq!(
        controller.handle_event(TrayEvent::MenuSelected(TrayMenuItem::ExitTray)),
        vec![TrayAction::ExitTray]
    );
}

#[test]
fn start_service_routes_by_mode() {
    let mut installed = TrayController::new_installed();
    assert_eq!(
        installed.handle_event(TrayEvent::MenuSelected(TrayMenuItem::StartService)),
        vec![TrayAction::RunElevatedServiceStart]
    );
    let mut portable = TrayController::new_portable();
    assert_eq!(
        portable.handle_event(TrayEvent::MenuSelected(TrayMenuItem::StartService)),
        vec![TrayAction::SpawnServiceAfter(Duration::ZERO)]
    );
}
