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
fn portable_restart_notification_waits_for_spawn_and_negotiated_availability() {
    let mut controller = TrayController::new_portable();

    assert_eq!(
        controller.handle_event(TrayEvent::ChildServiceExited),
        vec![TrayAction::SpawnServiceAfter(Duration::from_secs(1))]
    );
    assert!(
        controller
            .handle_event(TrayEvent::StatusPollCompleted(ServiceState::Running {
                generation: 1,
            }))
            .is_empty()
    );
    assert_eq!(
        controller.handle_event(TrayEvent::PortableServiceSpawned),
        vec![TrayAction::PollStatus]
    );
    assert!(
        controller
            .handle_event(TrayEvent::StatusPollCompleted(ServiceState::Unavailable))
            .is_empty()
    );
    assert_eq!(
        controller.handle_event(TrayEvent::StatusPollCompleted(ServiceState::Running {
            generation: 2,
        })),
        vec![TrayAction::NotifyPortableChildRestart]
    );
    assert!(
        controller
            .handle_event(TrayEvent::StatusPollCompleted(ServiceState::Running {
                generation: 2,
            }))
            .is_empty()
    );
}

#[test]
fn manual_portable_restart_does_not_notify_the_old_child() {
    let mut controller = TrayController::new_portable();
    controller.observe_service_state(ServiceState::Running { generation: 4 });

    assert_eq!(
        controller.handle_event(TrayEvent::MenuSelected(TrayMenuItem::RestartService)),
        vec![TrayAction::SendIpcShutdown]
    );
    assert!(
        controller
            .handle_event(TrayEvent::StatusPollCompleted(ServiceState::Running {
                generation: 4,
            }))
            .is_empty()
    );
    assert_eq!(
        controller.handle_event(TrayEvent::ChildServiceExited),
        vec![TrayAction::SpawnServiceAfter(Duration::from_secs(1))]
    );
    assert_eq!(
        controller.handle_event(TrayEvent::PortableServiceSpawned),
        vec![TrayAction::PollStatus]
    );
    assert_eq!(
        controller.handle_event(TrayEvent::StatusPollCompleted(ServiceState::Running {
            generation: 5,
        })),
        vec![TrayAction::NotifyPortableChildRestart]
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

#[test]
fn starting_service_offers_no_lifecycle_commands() {
    let mut controller = TrayController::new();
    controller.observe_service_state(ServiceState::Starting);

    let menu = controller.menu();
    assert!(!menu.contains(&TrayMenuItem::StartService));
    assert!(!menu.contains(&TrayMenuItem::RestartService));
    assert!(!menu.contains(&TrayMenuItem::ShutDownServer));
    assert!(menu.contains(&TrayMenuItem::RefreshReconnect));
    assert_eq!(controller.status_label(), "Service starting");
}

#[test]
fn permission_denied_service_offers_only_recovery_commands() {
    let mut controller = TrayController::new_installed();
    controller.observe_service_state(ServiceState::PermissionDenied);

    let menu = controller.menu();
    assert!(menu.contains(&TrayMenuItem::RefreshReconnect));
    assert!(!menu.contains(&TrayMenuItem::ShutDownServer));
    assert!(!menu.contains(&TrayMenuItem::RestartService));
    assert_eq!(
        controller.status_label(),
        "Service denied this client; restart the tray from an account allowed to use FFinder"
    );
}

#[test]
fn starting_service_does_not_reset_restart_backoff() {
    let mut controller = TrayController::new_portable();
    controller.handle_event(TrayEvent::ChildServiceExited);
    // Second exit must still double: a not-yet-running service is no evidence
    // of recovery.
    controller.observe_service_state(ServiceState::Starting);
    let actions = controller.handle_event(TrayEvent::ChildServiceExited);
    assert_eq!(
        actions,
        vec![TrayAction::SpawnServiceAfter(Duration::from_secs(2))]
    );
}

#[test]
fn hiding_then_clicking_the_icon_reopens_the_hud() {
    let mut controller = TrayController::new();
    assert_eq!(
        controller.handle_event(TrayEvent::HudCloseRequested),
        vec![TrayAction::HideHud]
    );
    // Close-to-hide must leave the tray able to bring the HUD back.
    assert_eq!(
        controller.handle_event(TrayEvent::IconClicked),
        vec![TrayAction::ShowHud]
    );
}
