//! Unified FFinder application shell: one binary, explicit role dispatch.

pub mod single_instance;
pub mod startup_registry;
pub mod tray;
#[cfg(windows)]
pub mod tray_app;
#[cfg(windows)]
pub mod tray_shell;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppRole {
    /// Background service role; payload is the argument list after `service`.
    Service(Vec<String>),
    /// Per-user tray + in-process HUD role.
    Tray,
    /// Plain window (previous `ffinder-gui` behavior).
    Gui,
    /// Administrative commands; payload is the argument list after `admin`.
    Admin(Vec<String>),
    /// Existing CLI verbs; payload is the full unmodified argument list.
    Cli(Vec<String>),
}

pub fn parse_role(args: &[String]) -> AppRole {
    match args.get(1).map(String::as_str) {
        Some("service") => AppRole::Service(args[2..].to_vec()),
        Some("tray") => AppRole::Tray,
        Some("gui") => AppRole::Gui,
        Some("admin") => AppRole::Admin(args[2..].to_vec()),
        _ => AppRole::Cli(args.to_vec()),
    }
}

/// Parsed administrative command from the arguments after `admin`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdminCommand {
    /// Send the authorized IPC `Shutdown` request to the service pipe.
    Shutdown { pipe: String },
    /// Register the Windows service (elevated); `--auto-start` selects
    /// automatic start at boot instead of demand start.
    ServiceInstall { auto_start: bool },
    /// Remove the Windows service registration (elevated).
    ServiceUninstall,
    /// Start the installed Windows service (elevated).
    ServiceStart,
    /// Stop the installed Windows service (elevated).
    ServiceStop,
    /// Register the tray role to start at the current user's login.
    StartupEnable,
    /// Remove the tray login registration.
    StartupDisable,
    /// Report whether the tray login registration exists.
    StartupStatus,
}

/// Usage error for an unknown or malformed `admin` invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminUsageError(pub String);

impl std::fmt::Display for AdminUsageError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}", self.0)
    }
}

impl std::error::Error for AdminUsageError {}

pub fn parse_admin_command(args: &[String]) -> Result<AdminCommand, AdminUsageError> {
    match args.first().map(String::as_str) {
        Some("shutdown") => {
            let mut pipe = ffinder_service_host::DEFAULT_PIPE_NAME.to_string();
            let mut rest = args[1..].iter();
            while let Some(argument) = rest.next() {
                match argument.as_str() {
                    "--pipe" => {
                        pipe = rest
                            .next()
                            .ok_or_else(|| {
                                AdminUsageError("--pipe requires a pipe segment value".to_string())
                            })?
                            .clone();
                    }
                    other => {
                        return Err(AdminUsageError(format!("unknown shutdown option: {other}")));
                    }
                }
            }
            Ok(AdminCommand::Shutdown { pipe })
        }
        Some("service") => match args.get(1).map(String::as_str) {
            Some("install") => {
                let mut auto_start = false;
                for argument in &args[2..] {
                    match argument.as_str() {
                        "--auto-start" => auto_start = true,
                        other => {
                            return Err(AdminUsageError(format!(
                                "unknown service install option: {other}"
                            )));
                        }
                    }
                }
                Ok(AdminCommand::ServiceInstall { auto_start })
            }
            Some(verb @ ("uninstall" | "start" | "stop")) => {
                if let Some(extra) = args.get(2) {
                    return Err(AdminUsageError(format!(
                        "unknown service {verb} option: {extra}"
                    )));
                }
                Ok(match verb {
                    "uninstall" => AdminCommand::ServiceUninstall,
                    "start" => AdminCommand::ServiceStart,
                    _ => AdminCommand::ServiceStop,
                })
            }
            Some(other) => Err(AdminUsageError(format!("unknown service command: {other}"))),
            None => Err(AdminUsageError("missing service command".to_string())),
        },
        Some("startup") => match args.get(1).map(String::as_str) {
            Some("enable") => Ok(AdminCommand::StartupEnable),
            Some("disable") => Ok(AdminCommand::StartupDisable),
            Some("status") => Ok(AdminCommand::StartupStatus),
            Some(other) => Err(AdminUsageError(format!("unknown startup command: {other}"))),
            None => Err(AdminUsageError("missing startup command".to_string())),
        },
        Some(other) => Err(AdminUsageError(format!("unknown admin command: {other}"))),
        None => Err(AdminUsageError("missing admin command".to_string())),
    }
}

/// Executes an administrative command and returns a process exit code
/// matching the CLI exit-code table (0 success, 2 usage, 3 service
/// unavailable, 6 permission denied).
pub fn run_admin_command(command: AdminCommand) -> i32 {
    match command {
        AdminCommand::Shutdown { pipe } => {
            let pipe_name = match ffinder_ipc::NamedPipeName::new(&pipe) {
                Ok(pipe_name) => pipe_name,
                Err(error) => {
                    eprintln!("ffinder admin: invalid pipe name: {error:?}");
                    return 2;
                }
            };
            let client_sid =
                ffinder_ipc::current_process_user_sid().unwrap_or_else(|_| "S-1-0-0".to_string());
            let identity = ffinder_ipc::ClientIdentity::local_user(client_sid);
            match ffinder_ipc::NamedPipeTransport::send_request(
                &pipe_name,
                identity,
                ffinder_ipc::IpcRequest::Shutdown,
            ) {
                Ok(ffinder_ipc::IpcResponse::ShutdownAccepted) => {
                    println!("ffinder admin: shutdown accepted");
                    0
                }
                Ok(ffinder_ipc::IpcResponse::Error {
                    code: ffinder_ipc::IpcErrorCode::PermissionDenied,
                    message,
                }) => {
                    eprintln!("ffinder admin: shutdown denied: {message}");
                    6
                }
                Ok(other) => {
                    eprintln!("ffinder admin: unexpected shutdown response: {other:?}");
                    1
                }
                Err(error) => {
                    eprintln!("ffinder admin: service unavailable: {error:?}");
                    3
                }
            }
        }
        AdminCommand::ServiceInstall { auto_start } => run_service_lifecycle(
            ffinder_service_host::ServiceLifecycleAction::Install,
            if auto_start {
                ffinder_service_host::ServiceStartMode::Auto
            } else {
                ffinder_service_host::ServiceStartMode::Demand
            },
        ),
        AdminCommand::ServiceUninstall => run_service_lifecycle(
            ffinder_service_host::ServiceLifecycleAction::Uninstall,
            ffinder_service_host::ServiceStartMode::Demand,
        ),
        AdminCommand::ServiceStart => run_service_lifecycle(
            ffinder_service_host::ServiceLifecycleAction::Start,
            ffinder_service_host::ServiceStartMode::Demand,
        ),
        AdminCommand::ServiceStop => run_service_lifecycle(
            ffinder_service_host::ServiceLifecycleAction::Stop,
            ffinder_service_host::ServiceStartMode::Demand,
        ),
        AdminCommand::StartupEnable => {
            let Ok(exe) = std::env::current_exe() else {
                eprintln!("ffinder admin: current executable path is unavailable");
                return 1;
            };
            let registry = startup_registry::StartupRegistry::for_tray();
            match registry.enable(&exe.to_string_lossy()) {
                Ok(()) => {
                    println!("ffinder admin: tray startup registration enabled");
                    0
                }
                Err(error) => {
                    eprintln!("ffinder admin: startup enable failed: {error}");
                    1
                }
            }
        }
        AdminCommand::StartupDisable => {
            let registry = startup_registry::StartupRegistry::for_tray();
            match registry.disable() {
                Ok(()) => {
                    println!("ffinder admin: tray startup registration disabled");
                    0
                }
                Err(error) => {
                    eprintln!("ffinder admin: startup disable failed: {error}");
                    1
                }
            }
        }
        AdminCommand::StartupStatus => {
            let registry = startup_registry::StartupRegistry::for_tray();
            match registry.status() {
                Ok(true) => {
                    println!("ffinder admin: tray startup registration is enabled");
                    0
                }
                Ok(false) => {
                    println!("ffinder admin: tray startup registration is disabled");
                    0
                }
                Err(error) => {
                    eprintln!("ffinder admin: startup status failed: {error}");
                    1
                }
            }
        }
    }
}

/// Win32 ERROR_ACCESS_DENIED, mapped to the CLI permission-denied exit code.
const WIN32_ACCESS_DENIED: u32 = 5;

fn run_service_lifecycle(
    action: ffinder_service_host::ServiceLifecycleAction,
    start_mode: ffinder_service_host::ServiceStartMode,
) -> i32 {
    use ffinder_service_host::{
        ServiceLifecycleAction, ServiceManager, ServiceManagerError, WindowsServiceManager,
        default_folder_root_config_path, plan_service_lifecycle_action_with_start_mode,
    };

    let Ok(exe) = std::env::current_exe() else {
        eprintln!("ffinder admin: current executable path is unavailable");
        return 1;
    };
    let plan = match plan_service_lifecycle_action_with_start_mode(
        action,
        exe,
        default_folder_root_config_path(),
        start_mode,
    ) {
        Ok(plan) => plan,
        Err(error) => {
            eprintln!("ffinder admin: {error}");
            return 2;
        }
    };
    let manager = WindowsServiceManager::new();
    let outcome = match action {
        ServiceLifecycleAction::Install => manager.install(&plan),
        ServiceLifecycleAction::Start => manager.start(plan.service_name()),
        ServiceLifecycleAction::Stop => manager.stop(plan.service_name()),
        ServiceLifecycleAction::Uninstall => manager.uninstall(plan.service_name()),
    };
    match outcome {
        Ok(()) => {
            println!("ffinder admin: service {action:?} completed");
            0
        }
        Err(ServiceManagerError::Win32 { operation, code }) if code == WIN32_ACCESS_DENIED => {
            eprintln!(
                "ffinder admin: {operation} was denied; run this command from an elevated prompt"
            );
            6
        }
        Err(error) => {
            eprintln!("ffinder admin: service {action:?} failed: {error}");
            1
        }
    }
}
