use std::time::{SystemTime, UNIX_EPOCH};

use ffinder_ipc::{ClientIdentity, IpcRequest, IpcResponse, NamedPipeName, NamedPipeTransport};
use ffinder_service_host::{ServiceHostConfig, run_service_host_request_count};

#[test]
fn service_host_serves_status_over_named_pipe_with_persisted_folder_config_path() {
    let unique = format!(
        "ffinder-service-host-test-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time after epoch")
            .as_nanos()
    );
    let pipe = NamedPipeName::new(&unique).expect("pipe name");
    let config_path = std::env::temp_dir().join(format!("{unique}.ffroots"));
    let _ = std::fs::remove_file(&config_path);

    let config = ServiceHostConfig::from_args([
        "ffinder-service-host",
        "--pipe",
        &unique,
        "--folder-root-config",
        config_path.to_str().expect("utf-8 temp path"),
        "--request-limit",
        "1",
    ])
    .expect("config parses");
    let expected_config_path = config_path.clone();

    let server = std::thread::spawn(move || {
        run_service_host_request_count(config, 1).expect("service host runs")
    });

    let response = NamedPipeTransport::send_request(
        &pipe,
        ClientIdentity::local_user("S-1-5-21-test"),
        IpcRequest::Status,
    )
    .expect("status response");

    assert!(matches!(response, IpcResponse::Status(_)));

    let report = server.join().expect("server thread joins");
    assert_eq!(report.requests_served(), 1);
    assert_eq!(report.folder_root_config_path(), &expected_config_path);
}
