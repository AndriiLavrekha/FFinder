use ffinder_app::{AppRole, parse_role};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match parse_role(&args) {
        AppRole::Service(role_args) => {
            std::process::exit(ffinder_service_host::run_service_role(&role_args));
        }
        AppRole::Tray => {
            // Tray role lands in Milestone 4; until then reuse the plain window.
            if let Err(error) = ffinder_gui::run_gui_app() {
                eprintln!("ffinder tray startup error: {error}");
                std::process::exit(1);
            }
        }
        AppRole::Gui => {
            if let Err(error) = ffinder_gui::run_gui_app() {
                eprintln!("ffinder gui startup error: {error}");
                std::process::exit(1);
            }
        }
        AppRole::Admin(role_args) => {
            // Admin commands land in Milestone 6.
            eprintln!(
                "ffinder admin: unknown or not-yet-supported command: {:?}",
                role_args
            );
            std::process::exit(2);
        }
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
