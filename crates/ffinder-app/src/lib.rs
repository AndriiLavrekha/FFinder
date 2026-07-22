//! Unified FFinder application shell: one binary, explicit role dispatch.

pub mod single_instance;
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
    }
}
