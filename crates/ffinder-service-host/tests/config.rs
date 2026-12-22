use std::path::PathBuf;

use ffinder_service_host::{
    ServiceHostConfig, ServiceHostConfigError, default_folder_root_config_path,
};

#[test]
fn service_host_config_accepts_explicit_folder_root_config_path() {
    let config = ServiceHostConfig::from_args([
        "ffinder-service-host",
        "--pipe",
        "ffinder-prod",
        "--folder-root-config",
        "D:/state/folder-roots.ffroots",
        "--request-limit",
        "25",
    ])
    .expect("config parses");

    assert_eq!(config.pipe_name(), "ffinder-prod");
    assert_eq!(
        config.folder_root_config_path(),
        &PathBuf::from("D:/state/folder-roots.ffroots")
    );
    assert_eq!(config.request_limit(), Some(25));
}

#[test]
fn service_host_config_rejects_missing_folder_root_config_value() {
    let error =
        ServiceHostConfig::from_args(["ffinder-service-host", "--folder-root-config"]).unwrap_err();

    assert_eq!(
        error,
        ServiceHostConfigError::MissingValue("--folder-root-config")
    );
}

#[test]
fn default_folder_root_config_path_uses_project_owned_file_name() {
    let path = default_folder_root_config_path().unwrap();

    assert_eq!(
        path,
        PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap())
            .join("FFinder")
            .join("folder-roots.ffroots")
    );
}

#[test]
fn default_pipe_name_matches_gui_and_cli_default() {
    let config = ServiceHostConfig::from_args(["ffinder-service-host"]).expect("default config");
    assert_eq!(
        config.pipe_name(),
        format!(
            "ffinder-user-{}",
            ffinder_ipc::current_process_user_sid().unwrap()
        )
    );
}

#[test]
fn service_host_config_accepts_windows_service_mode() {
    let config = ServiceHostConfig::from_args([
        "ffinder-service-host",
        "--windows-service",
        "--folder-root-config",
        "D:/state/folder-roots.ffroots",
    ])
    .expect("config parses");

    assert!(config.windows_service());
    assert_eq!(
        config.folder_root_config_path(),
        &PathBuf::from("D:/state/folder-roots.ffroots")
    );
}
