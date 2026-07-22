use ffinder_app::{AdminCommand, parse_admin_command};

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|value| (*value).to_string()).collect()
}

#[test]
fn admin_shutdown_parses_with_default_and_explicit_pipe() {
    assert_eq!(
        parse_admin_command(&args(&["shutdown"])).expect("default parse"),
        AdminCommand::Shutdown {
            pipe: "ffinder-service".to_string()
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
