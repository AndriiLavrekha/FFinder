use ffinder_app::{AdminCommand, parse_admin_command};

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|value| (*value).to_string()).collect()
}

#[test]
fn admin_shutdown_parses_with_default_and_explicit_pipe() {
    assert_eq!(
        parse_admin_command(&args(&["shutdown"])).expect("default parse"),
        AdminCommand::Shutdown {
            pipe: format!(
                "ffinder-user-{}",
                ffinder_ipc::current_process_user_sid().unwrap()
            )
        }
    );
    assert_eq!(
        parse_admin_command(&args(&["shutdown", "--pipe", "ffinder-test-x"])).expect("pipe parse"),
        AdminCommand::Shutdown {
            pipe: "ffinder-test-x".to_string()
        }
    );
}

#[test]
fn unknown_admin_command_is_a_usage_error() {
    assert!(parse_admin_command(&args(&["frobnicate"])).is_err());
    assert!(parse_admin_command(&args(&[])).is_err());
    assert!(parse_admin_command(&args(&["shutdown", "--pipe"])).is_err());
    assert!(parse_admin_command(&args(&["shutdown", "--bogus"])).is_err());
}

#[test]
fn admin_service_commands_parse() {
    assert_eq!(
        parse_admin_command(&args(&["service", "install", "--auto-start"])).expect("auto install"),
        AdminCommand::ServiceInstall { auto_start: true }
    );
    assert_eq!(
        parse_admin_command(&args(&["service", "install"])).expect("demand install"),
        AdminCommand::ServiceInstall { auto_start: false }
    );
    assert_eq!(
        parse_admin_command(&args(&["service", "uninstall"])).expect("uninstall"),
        AdminCommand::ServiceUninstall
    );
    assert_eq!(
        parse_admin_command(&args(&["service", "start"])).expect("start"),
        AdminCommand::ServiceStart
    );
    assert_eq!(
        parse_admin_command(&args(&["service", "stop"])).expect("stop"),
        AdminCommand::ServiceStop
    );
    assert!(parse_admin_command(&args(&["service"])).is_err());
    assert!(parse_admin_command(&args(&["service", "explode"])).is_err());
    assert!(parse_admin_command(&args(&["service", "uninstall", "--auto-start"])).is_err());
}

#[test]
fn admin_startup_commands_parse() {
    assert_eq!(
        parse_admin_command(&args(&["startup", "enable"])).expect("enable"),
        AdminCommand::StartupEnable
    );
    assert_eq!(
        parse_admin_command(&args(&["startup", "disable"])).expect("disable"),
        AdminCommand::StartupDisable
    );
    assert_eq!(
        parse_admin_command(&args(&["startup", "status"])).expect("status"),
        AdminCommand::StartupStatus
    );
    assert!(parse_admin_command(&args(&["startup"])).is_err());
    assert!(parse_admin_command(&args(&["startup", "explode"])).is_err());
}

#[cfg(windows)]
#[test]
fn missing_user_profile_never_falls_back_to_shared_settings() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_ffinder"))
        .args(["service", "--request-limit", "1"])
        .env_remove("LOCALAPPDATA")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("LOCALAPPDATA"));
}

#[cfg(windows)]
#[test]
fn redirected_cache_is_opt_in_and_respects_disabled_policy_across_commands() {
    let base = std::env::temp_dir().join(format!(
        "ffinder-cache-cli-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let run = |action: &str| {
        let result = std::process::Command::new(env!("CARGO_BIN_EXE_ffinder"))
            .env("LOCALAPPDATA", &base)
            .args(["admin", "cache", action])
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        String::from_utf8(result.stdout).unwrap()
    };
    assert!(run("status").contains("disabled"));
    assert!(!base.exists());
    assert!(run("disable").contains("disabled"));
    assert!(run("clear").contains("disabled"));
    assert!(run("status").contains("disabled"));
    assert!(run("enable").contains("enabled"));
    let config = base.join("FFinder/folder-roots.ffroots");
    std::fs::write(&config, "ffinder-folder-roots-v1\n").unwrap();
    assert!(run("clear").contains("enabled"));
    assert!(run("disable").contains("disabled"));
    assert!(run("status").contains("disabled"));
    assert_eq!(
        std::fs::read_to_string(config).unwrap(),
        "ffinder-folder-roots-v1\n"
    );
    std::fs::remove_dir_all(base).unwrap();
    assert!(parse_admin_command(&args(&["cache", "enable", "extra"])).is_err());
}
