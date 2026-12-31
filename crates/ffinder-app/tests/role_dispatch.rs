use ffinder_app::{AppRole, parse_role};

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|value| (*value).to_string()).collect()
}

#[test]
fn service_first_argument_selects_service_role_and_keeps_flags() {
    let role = parse_role(&args(&[
        "ffinder.exe",
        "service",
        "--pipe",
        "ffinder-service",
        "--windows-service",
    ]));
    assert_eq!(
        role,
        AppRole::Service(args(&["--pipe", "ffinder-service", "--windows-service"]))
    );
}

#[test]
fn tray_and_gui_first_arguments_select_ui_roles() {
    assert_eq!(parse_role(&args(&["ffinder.exe", "tray"])), AppRole::Tray);
    assert_eq!(parse_role(&args(&["ffinder.exe", "gui"])), AppRole::Gui);
}

#[test]
fn admin_first_argument_selects_admin_role_with_remaining_args() {
    let role = parse_role(&args(&["ffinder.exe", "admin", "shutdown"]));
    assert_eq!(role, AppRole::Admin(args(&["shutdown"])));
}

#[test]
fn explorer_uses_a_literal_folder_and_never_treats_extra_arguments_as_a_query() {
    assert_eq!(
        parse_role(&args(&["ffinder.exe", "search-here", r"C:\A & B"])),
        AppRole::Tray
    );
    assert_ne!(
        parse_role(&args(&["ffinder.exe", "search-here", r"C:\a", "extra"])),
        AppRole::Tray
    );
}

#[test]
fn unknown_first_argument_falls_through_to_cli_with_full_args() {
    let full = args(&["ffinder.exe", "status", "--output", "json"]);
    assert_eq!(parse_role(&full), AppRole::Cli(full.clone()));
}

#[test]
fn version_flag_prints_the_version_and_nothing_else() {
    for flag in ["--version", "-V"] {
        assert_eq!(parse_role(&args(&["ffinder.exe", flag])), AppRole::Version);
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_ffinder"))
            .arg(flag)
            .output()
            .unwrap();
        assert!(output.status.success());
        assert!(output.stderr.is_empty());
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            format!("ffinder {}\n", ffinder_app::VERSION)
        );
    }
}

#[test]
fn opening_the_executable_starts_the_tray_and_shows_search() {
    let full = args(&["ffinder.exe"]);
    assert_eq!(parse_role(&full), AppRole::Tray);
}

#[test]
fn extract_worker_role_requires_exact_single_argument() {
    assert_eq!(
        parse_role(&args(&["ffinder.exe", "extract-worker"])),
        AppRole::Worker
    );
    assert_ne!(
        parse_role(&args(&["ffinder.exe", "extract-worker", "extra"])),
        AppRole::Worker
    );
}

#[test]
fn mcp_first_argument_selects_mcp_role_with_flags() {
    let role = parse_role(&args(&[
        "ffinder.exe",
        "mcp",
        "--root",
        r"C:\Projects",
        "--allow-content",
    ]));
    assert_eq!(
        role,
        AppRole::Mcp(args(&["--root", r"C:\Projects", "--allow-content"]))
    );
}
