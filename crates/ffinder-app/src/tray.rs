//! Pure tray controller state machine: menu construction, event handling,
//! and portable-service supervision with bounded restart backoff. No FFI,
//! no threads — the shell layer executes the returned actions.

use std::time::Duration;

const RESTART_BACKOFF_INITIAL: Duration = Duration::from_secs(1);
const RESTART_BACKOFF_CAP: Duration = Duration::from_secs(60);

/// Observed state of the background service, as seen by the tray.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceState {
    Running {
        generation: u64,
    },
    Unavailable,
    /// Reachable but still coming up; not yet evidence of a healthy service.
    Starting,
    Restarting,
    ShuttingDown,
    /// Reachable, but the service refused this client.
    PermissionDenied,
}

/// How the tray manages the background service lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayServiceMode {
    /// An installed Windows service: start and shutdown go through the
    /// elevation helper because SCM operations are administrator-gated.
    Installed,
    /// Portable mode: the tray spawns and supervises the service as an
    /// ordinary user process and shuts it down over IPC as the same user.
    Portable,
}

/// Items shown in the tray context menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayMenuItem {
    ShowHud,
    HideHud,
    RefreshReconnect,
    ServiceStatusLabel,
    StartService,
    RestartService,
    ShutDownServer,
    ExitTray,
}

/// Inputs delivered to the controller by the shell layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayEvent {
    IconClicked,
    MenuSelected(TrayMenuItem),
    HudCloseRequested,
    ChildServiceExited,
    PortableServiceSpawned,
    StatusPollCompleted(ServiceState),
}

/// Effects the shell layer must execute in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    ShowHud,
    HideHud,
    PollStatus,
    SpawnServiceAfter(Duration),
    NotifyPortableChildRestart,
    RunElevatedAdminShutdown,
    RunElevatedServiceStart,
    SendIpcShutdown,
    ExitTray,
}

/// Pure tray state machine; see module docs.
#[derive(Debug, Clone)]
pub struct TrayController {
    mode: TrayServiceMode,
    service_state: ServiceState,
    next_restart_backoff: Duration,
    restart_notification_pending: bool,
    replacement_spawned: bool,
}

impl TrayController {
    /// Defaults to installed-service mode.
    #[must_use]
    pub fn new() -> Self {
        Self::new_installed()
    }

    #[must_use]
    pub fn new_installed() -> Self {
        Self::with_mode(TrayServiceMode::Installed)
    }

    #[must_use]
    pub fn new_portable() -> Self {
        Self::with_mode(TrayServiceMode::Portable)
    }

    #[must_use]
    pub fn with_mode(mode: TrayServiceMode) -> Self {
        Self {
            mode,
            service_state: ServiceState::Unavailable,
            next_restart_backoff: RESTART_BACKOFF_INITIAL,
            restart_notification_pending: false,
            replacement_spawned: false,
        }
    }

    #[must_use]
    pub const fn mode(&self) -> TrayServiceMode {
        self.mode
    }

    #[must_use]
    pub const fn service_state(&self) -> ServiceState {
        self.service_state
    }

    /// Records the latest observed service state; a running service resets
    /// the restart backoff.
    pub fn observe_service_state(&mut self, state: ServiceState) {
        if matches!(state, ServiceState::Running { .. }) {
            self.next_restart_backoff = RESTART_BACKOFF_INITIAL;
        }
        self.service_state = state;
    }

    /// Builds the context menu for the current service state.
    #[must_use]
    pub fn menu(&self) -> Vec<TrayMenuItem> {
        let mut menu = vec![
            TrayMenuItem::ShowHud,
            TrayMenuItem::HideHud,
            TrayMenuItem::RefreshReconnect,
            TrayMenuItem::ServiceStatusLabel,
        ];
        match self.service_state {
            ServiceState::Running { .. } => {
                menu.push(TrayMenuItem::RestartService);
                menu.push(TrayMenuItem::ShutDownServer);
            }
            ServiceState::Unavailable => {
                menu.push(TrayMenuItem::StartService);
            }
            // Starting and shutting down are transitional; permission denied
            // cannot be repaired by a lifecycle command from this account.
            ServiceState::Starting
            | ServiceState::Restarting
            | ServiceState::ShuttingDown
            | ServiceState::PermissionDenied => {}
        }
        menu.push(TrayMenuItem::ExitTray);
        menu
    }

    /// Human-readable status line for the menu's status label.
    #[must_use]
    pub fn status_label(&self) -> String {
        match self.service_state {
            ServiceState::Running { generation } => {
                format!("Service running (generation {generation})")
            }
            ServiceState::Unavailable => "Service unavailable".to_string(),
            ServiceState::Starting => "Service starting".to_string(),
            ServiceState::Restarting => "Service restarting".to_string(),
            ServiceState::ShuttingDown => "Service shutting down".to_string(),
            ServiceState::PermissionDenied => {
                "Service denied this client; restart the tray from an account allowed to use FFinder"
                    .to_string()
            }
        }
    }

    /// Handles one event and returns the actions the shell must execute.
    pub fn handle_event(&mut self, event: TrayEvent) -> Vec<TrayAction> {
        match event {
            TrayEvent::IconClicked => vec![TrayAction::ShowHud],
            TrayEvent::HudCloseRequested => vec![TrayAction::HideHud],
            TrayEvent::MenuSelected(item) => self.handle_menu_selection(item),
            TrayEvent::ChildServiceExited => {
                let delay = self.next_restart_backoff;
                self.next_restart_backoff =
                    (self.next_restart_backoff * 2).min(RESTART_BACKOFF_CAP);
                self.service_state = ServiceState::Unavailable;
                self.restart_notification_pending = true;
                self.replacement_spawned = false;
                vec![TrayAction::SpawnServiceAfter(delay)]
            }
            TrayEvent::PortableServiceSpawned => {
                self.replacement_spawned = true;
                vec![TrayAction::PollStatus]
            }
            TrayEvent::StatusPollCompleted(state) => {
                self.observe_service_state(state);
                if self.mode == TrayServiceMode::Portable
                    && self.restart_notification_pending
                    && self.replacement_spawned
                    && matches!(state, ServiceState::Running { .. })
                {
                    self.restart_notification_pending = false;
                    self.replacement_spawned = false;
                    vec![TrayAction::NotifyPortableChildRestart]
                } else {
                    Vec::new()
                }
            }
        }
    }

    fn handle_menu_selection(&mut self, item: TrayMenuItem) -> Vec<TrayAction> {
        match item {
            TrayMenuItem::ShowHud => vec![TrayAction::ShowHud],
            TrayMenuItem::HideHud => vec![TrayAction::HideHud],
            TrayMenuItem::RefreshReconnect | TrayMenuItem::ServiceStatusLabel => {
                vec![TrayAction::PollStatus]
            }
            TrayMenuItem::StartService => match self.mode {
                TrayServiceMode::Installed => vec![TrayAction::RunElevatedServiceStart],
                TrayServiceMode::Portable => vec![TrayAction::SpawnServiceAfter(Duration::ZERO)],
            },
            TrayMenuItem::RestartService => match self.mode {
                TrayServiceMode::Installed => vec![
                    TrayAction::RunElevatedAdminShutdown,
                    TrayAction::RunElevatedServiceStart,
                ],
                TrayServiceMode::Portable => {
                    self.restart_notification_pending = true;
                    self.replacement_spawned = false;
                    // The tracked child must exit before a replacement is
                    // scheduled. Otherwise an in-flight status probe could
                    // still observe the old service as ready.
                    vec![TrayAction::SendIpcShutdown]
                }
            },
            TrayMenuItem::ShutDownServer => match self.mode {
                TrayServiceMode::Installed => vec![TrayAction::RunElevatedAdminShutdown],
                TrayServiceMode::Portable => vec![TrayAction::SendIpcShutdown],
            },
            TrayMenuItem::ExitTray => vec![TrayAction::ExitTray],
        }
    }
}

impl Default for TrayController {
    fn default() -> Self {
        Self::new()
    }
}
