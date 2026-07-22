//! Unified FFinder application shell: one binary, explicit role dispatch.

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
