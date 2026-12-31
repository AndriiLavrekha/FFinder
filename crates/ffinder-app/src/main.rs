use ffinder_app::{AppRole, parse_role};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match parse_role(&args) {
        AppRole::Service(role_args) => {
            std::process::exit(ffinder_service_host::run_service_role(&role_args));
        }
        #[cfg(windows)]
        AppRole::Tray => {
            std::process::exit(ffinder_app::tray_app::run_tray_app(&args[1..]));
        }
        #[cfg(not(windows))]
        AppRole::Tray => {
            eprintln!("ffinder tray: the tray role is only available on Windows");
            std::process::exit(1);
        }
        AppRole::Gui => {
            if let Err(error) = ffinder_gui::run_gui_app(
                ffinder_app::file_actions(),
                ffinder_app::startup_handler(),
                ffinder_app::explorer_handler(),
                None,
            ) {
                eprintln!("ffinder gui startup error: {error}");
                std::process::exit(1);
            }
        }
        AppRole::Admin(role_args) => match ffinder_app::parse_admin_command(&role_args) {
            Ok(command) => std::process::exit(ffinder_app::run_admin_command(command)),
            Err(error) => {
                eprintln!("ffinder admin: {error}");
                eprintln!(
                    "usage: ffinder admin shutdown [--pipe <segment>] | service uninstall|stop | startup enable|disable|status | cache enable|disable|clear|status"
                );
                std::process::exit(2);
            }
        },
        #[cfg(windows)]
        AppRole::Worker => {
            std::process::exit(ffinder_app::extract::run_worker());
        }
        #[cfg(not(windows))]
        AppRole::Worker => {
            std::process::exit(2);
        }
        #[cfg(windows)]
        AppRole::Mcp(role_args) => {
            std::process::exit(ffinder_app::mcp::run_mcp_role(&role_args));
        }
        #[cfg(not(windows))]
        AppRole::Mcp(_) => {
            eprintln!("ffinder mcp: the MCP role is only available on Windows");
            std::process::exit(1);
        }
        AppRole::Version => println!("ffinder {}", ffinder_app::VERSION),
        AppRole::Cli(full_args) => {
            let outcome = ffinder_cli::run(full_args);
            if !outcome.stdout.is_empty() {
                print!("{}", outcome.stdout);
            }
            if !outcome.stderr.is_empty() {
                eprint!("{}", outcome.stderr);
            }
            std::process::exit(outcome.exit_code);
        }
    }
}
