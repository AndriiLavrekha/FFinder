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
    Diagnostics,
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
    IconUnavailable,
    IconRestored,
    /// The keys that open the window were pressed in any program.
    ShortcutPressed,
    /// Whether Windows accepted the keys.
    ShortcutRegistered(bool),
    MenuSelected(TrayMenuItem),
    HudCloseRequested,
    ChildServiceExited,
    ShutdownFinished(bool),
    StatusPollCompleted(ServiceState),
}

/// Effects the shell layer must execute in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    ShowHud,
    HideHud,
    ShowDiagnostics,
    PollStatus,
    SpawnServiceAfter(Duration),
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
    restart_on_exit: bool,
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
            restart_on_exit: true,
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
            TrayMenuItem::Diagnostics,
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
            TrayEvent::IconClicked | TrayEvent::IconUnavailable | TrayEvent::ShortcutPressed => {
                vec![TrayAction::ShowHud]
            }
            TrayEvent::IconRestored | TrayEvent::ShortcutRegistered(_) => Vec::new(),
            TrayEvent::HudCloseRequested => vec![TrayAction::HideHud],
            TrayEvent::MenuSelected(item) => self.handle_menu_selection(item),
            TrayEvent::ShutdownFinished(accepted) => {
                let restart = self.service_state == ServiceState::Restarting;
                if !restart && self.service_state != ServiceState::ShuttingDown {
                    return Vec::new();
                }
                self.restart_on_exit = restart || !accepted;
                self.service_state = ServiceState::Unavailable;
                if restart && accepted {
                    vec![TrayAction::SpawnServiceAfter(RESTART_BACKOFF_INITIAL)]
                } else {
                    vec![TrayAction::PollStatus]
                }
            }
            TrayEvent::ChildServiceExited => {
                if matches!(
                    self.service_state,
                    ServiceState::Restarting | ServiceState::ShuttingDown
                ) {
                    return Vec::new();
                }
                if !self.restart_on_exit {
                    self.service_state = ServiceState::Unavailable;
                    return Vec::new();
                }
                let delay = self.next_restart_backoff;
                self.next_restart_backoff =
                    (self.next_restart_backoff * 2).min(RESTART_BACKOFF_CAP);
                self.service_state = ServiceState::Unavailable;
                vec![TrayAction::SpawnServiceAfter(delay)]
            }
            TrayEvent::StatusPollCompleted(state) => {
                if !matches!(
                    self.service_state,
                    ServiceState::Restarting | ServiceState::ShuttingDown
                ) {
                    self.observe_service_state(state);
                }
                Vec::new()
            }
        }
    }

    fn handle_menu_selection(&mut self, item: TrayMenuItem) -> Vec<TrayAction> {
        match item {
            TrayMenuItem::ShutDownServer => self.restart_on_exit = false,
            TrayMenuItem::StartService | TrayMenuItem::RestartService => {
                self.service_state = ServiceState::Starting;
                self.restart_on_exit = true
            }
            _ => {}
        }
        match item {
            TrayMenuItem::ShowHud => vec![TrayAction::ShowHud],
            TrayMenuItem::HideHud => vec![TrayAction::HideHud],
            TrayMenuItem::Diagnostics => vec![TrayAction::ShowHud, TrayAction::ShowDiagnostics],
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
                    self.service_state = ServiceState::Restarting;
                    vec![TrayAction::SendIpcShutdown]
                }
            },
            TrayMenuItem::ShutDownServer => match self.mode {
                TrayServiceMode::Installed => vec![TrayAction::RunElevatedAdminShutdown],
                TrayServiceMode::Portable => {
                    self.service_state = ServiceState::ShuttingDown;
                    vec![TrayAction::SendIpcShutdown]
                }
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
