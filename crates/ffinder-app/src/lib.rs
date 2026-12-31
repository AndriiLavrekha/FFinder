//! Unified FFinder application shell: one binary, explicit role dispatch.

#[cfg(windows)]
pub mod archives;
#[cfg(windows)]
pub mod extract;
#[cfg(windows)]
mod file_actions;
#[cfg(windows)]
mod installed_startup;
#[cfg(windows)]
pub mod launch_targets;
#[cfg(windows)]
pub mod lnk;
#[cfg(windows)]
mod locks;
#[cfg(windows)]
pub mod mcp;
#[cfg(windows)]
pub mod providers;
pub mod single_instance;
pub mod startup_registry;
pub mod tray;
#[cfg(windows)]
pub mod tray_app;
#[cfg(windows)]
pub mod tray_shell;
#[cfg(windows)]
mod updater;

use ffinder_gui::{StartupHandler, StartupMode};

/// The release that this program was built as.
pub const VERSION: &str = match option_env!("FFINDER_VERSION") {
    Some(version) => version,
    None => "0.0.0-dev",
};

/// Shell actions for the window, where this system has them.
#[must_use]
pub fn file_actions() -> Option<std::sync::Arc<dyn ffinder_gui::FileActions>> {
    #[cfg(windows)]
    return Some(std::sync::Arc::new(file_actions::WindowsFileActions));
    #[cfg(not(windows))]
    None
}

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
    /// Restricted out-of-process extraction worker (`extract-worker` only).
    Worker,
    /// Read-only stdio MCP server role (`mcp` + optional policy flags).
    Mcp(Vec<String>),
    /// Print the version and exit.
    Version,
    /// Existing CLI verbs; payload is the full unmodified argument list.
    Cli(Vec<String>),
}

pub fn parse_role(args: &[String]) -> AppRole {
    match args.get(1).map(String::as_str) {
        Some("service") => AppRole::Service(args[2..].to_vec()),
        None | Some("tray") => AppRole::Tray,
        Some("search-here") if args.len() == 3 => AppRole::Tray,
        Some("gui") => AppRole::Gui,
        Some("admin") => AppRole::Admin(args[2..].to_vec()),
        Some("extract-worker") if args.len() == 2 => AppRole::Worker,
        Some("mcp") => AppRole::Mcp(args[2..].to_vec()),
        Some("--version" | "-V") if args.len() == 2 => AppRole::Version,
        _ => AppRole::Cli(args.to_vec()),
    }
}

/// Parsed administrative command from the arguments after `admin`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdminCommand {
    Cache(ffinder_service_host::CacheAction),
    /// Install a downloaded update after the tray exits. Started by the tray.
    ApplyUpdate {
        version: semver::Version,
        show: bool,
    },
    /// Send the authorized IPC `Shutdown` request to the service pipe.
    Shutdown {
        pipe: String,
    },
    /// Register the Windows service (elevated); `--auto-start` selects
    /// automatic start at boot instead of demand start.
    ServiceInstall {
        auto_start: bool,
    },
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
            let mut pipe = ffinder_ipc::NamedPipeName::for_current_user()
                .map_err(|_| AdminUsageError("cannot identify the current Windows user".into()))?
                .segment()
                .to_owned();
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
        Some("apply-update") => match &args[1..] {
            [version, rest @ ..] if rest.is_empty() || rest == ["--show"] => {
                Ok(AdminCommand::ApplyUpdate {
                    version: semver::Version::parse(version)
                        .map_err(|error| AdminUsageError(format!("invalid version: {error}")))?,
                    show: !rest.is_empty(),
                })
            }
            _ => Err(AdminUsageError(
                "expected apply-update <version> [--show]".into(),
            )),
        },
        Some("cache") if args.len() == 2 => {
            use ffinder_service_host::CacheAction;
            Ok(AdminCommand::Cache(match args[1].as_str() {
                "status" => CacheAction::Status,
                "enable" => CacheAction::Enable,
                "disable" => CacheAction::Disable,
                "clear" => CacheAction::Clear,
                _ => {
                    return Err(AdminUsageError(
                        "expected cache status, enable, disable or clear".into(),
                    ));
                }
            }))
        }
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
        #[cfg(windows)]
        AdminCommand::ApplyUpdate { version, show } => updater::apply(&version, show),
        #[cfg(not(windows))]
        AdminCommand::ApplyUpdate { .. } => {
            eprintln!("ffinder admin: updates are only available on Windows");
            1
        }
        AdminCommand::Cache(action) => {
            let path = match ffinder_service_host::default_folder_root_config_path() {
                Ok(path) => path,
                Err(error) => {
                    eprintln!("ffinder admin: {error}");
                    return 2;
                }
            };
            match ffinder_service_host::manage_folder_cache(&path, action) {
                Ok(enabled) => {
                    println!(
                        "folder-cache={}",
                        if enabled { "enabled" } else { "disabled" }
                    );
                    0
                }
                Err(error) => {
                    eprintln!(
                        "ffinder admin: {error}. Stop the tray and service before changing cache settings."
                    );
                    1
                }
            }
        }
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
        AdminCommand::ServiceInstall { .. } | AdminCommand::ServiceStart => {
            eprintln!(
                "ffinder admin: machine service installation and startup are disabled in this per-user release"
            );
            2
        }
        AdminCommand::ServiceUninstall => run_service_lifecycle(
            ffinder_service_host::ServiceLifecycleAction::Uninstall,
            ffinder_service_host::ServiceStartMode::Demand,
        ),
        AdminCommand::ServiceStop => run_service_lifecycle(
            ffinder_service_host::ServiceLifecycleAction::Stop,
            ffinder_service_host::ServiceStartMode::Demand,
        ),
        AdminCommand::StartupEnable => run_startup(Some(StartupMode::Background)),
        AdminCommand::StartupDisable => run_startup(Some(StartupMode::Off)),
        AdminCommand::StartupStatus => run_startup(None),
    }
}

#[must_use]
pub fn startup_handler() -> Option<StartupHandler> {
    cfg!(windows).then_some(configure_startup)
}

#[must_use]
pub fn explorer_handler() -> Option<ffinder_gui::ExplorerHandler> {
    #[cfg(windows)]
    return Some(installed_startup::configure_explorer);
    #[cfg(not(windows))]
    None
}

#[cfg(windows)]
fn configure_startup(desired: Option<StartupMode>) -> Result<StartupMode, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mode = match installed_startup::configure(&exe, desired)? {
        Some(mode) => mode,
        None => startup_registry::StartupRegistry::for_tray()
            .configure(exe.to_str().ok_or("Invalid executable path")?, desired)?,
    };
    if desired.is_some_and(|wanted| wanted != mode) {
        return Err("Windows did not apply the startup change.".into());
    }
    Ok(mode)
}

#[cfg(not(windows))]
fn configure_startup(_: Option<StartupMode>) -> Result<StartupMode, String> {
    Err("Startup is only available on Windows.".into())
}

fn run_startup(desired: Option<StartupMode>) -> i32 {
    match configure_startup(desired) {
        Ok(mode) => {
            let state = match mode {
                StartupMode::Off => "disabled",
                StartupMode::Background => "enabled",
                StartupMode::Window => "enabled (open search window)",
            };
            println!("ffinder admin: tray startup registration is {state}");
            0
        }
        Err(error) => {
            eprintln!("ffinder admin: startup operation failed: {error}");
            1
        }
    }
}

fn run_service_lifecycle(
    action: ffinder_service_host::ServiceLifecycleAction,
    start_mode: ffinder_service_host::ServiceStartMode,
) -> i32 {
    use ffinder_service_host::{
        WindowsServiceManager, default_folder_root_config_path, execute_service_lifecycle,
        lifecycle_failure_exit_code, plan_service_lifecycle_action_with_start_mode,
    };

    let Ok(exe) = std::env::current_exe() else {
        eprintln!("ffinder admin: current executable path is unavailable");
        return 1;
    };
    let plan = match plan_service_lifecycle_action_with_start_mode(
        action,
        exe,
        match default_folder_root_config_path() {
            Ok(path) => path,
            Err(error) => {
                eprintln!("ffinder admin: {error}");
                return 1;
            }
        },
        start_mode,
    ) {
        Ok(plan) => plan,
        Err(error) => {
            eprintln!("ffinder admin: {error}");
            return 2;
        }
    };
    let manager = WindowsServiceManager::new();
    match execute_service_lifecycle(&manager, &plan) {
        Ok(()) => {
            println!("ffinder admin: service {action:?} completed");
            0
        }
        Err(failure) => {
            eprintln!("ffinder admin: {failure}");
            lifecycle_failure_exit_code(&failure)
        }
    }
}
