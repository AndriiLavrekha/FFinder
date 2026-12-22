use std::time::{SystemTime, UNIX_EPOCH};

use ffinder_daemon::{
    FolderReconciliationScheduler, FolderReconciliationTickLimits, FolderWatcherEvent,
    FolderWatcherPollLimits, ScriptedFolderWatcherRuntime,
};
use ffinder_ipc::{
    ClientIdentity, FolderRootFreshness, FolderRootWatchEventKind, IpcRequest, IpcResponse,
    NamedPipeName, NamedPipeTransport, ShutdownPolicy, StopSignal, current_process_user_sid,
};
use ffinder_service_host::{
    FolderRuntimeTickLimits, ServiceHostConfig, run_service_host_request_count,
    run_service_host_request_count_with_folder_runtime, run_service_host_until_shutdown,
};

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

#[test]
fn service_host_serves_until_authorized_shutdown() {
    let unique = format!(
        "ffinder-service-host-shutdown-test-{}-{}",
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
    ])
    .expect("config parses");

    let owner_sid = current_process_user_sid().expect("current process user SID");
    let policy = ShutdownPolicy::RequireOwnerSid(owner_sid);
    let stop = StopSignal::new().expect("stop signal");
    let server_stop = stop.clone();
    let server = std::thread::spawn(move || {
        run_service_host_until_shutdown(config, policy, &server_stop).expect("service host runs")
    });

    let status = NamedPipeTransport::send_request(
        &pipe,
        ClientIdentity::local_user("S-1-5-21-test"),
        IpcRequest::Status,
    )
    .expect("status response");
    assert!(matches!(status, IpcResponse::Status(_)));

    let shutdown = NamedPipeTransport::send_request(
        &pipe,
        ClientIdentity::local_user("S-1-5-21-test"),
        IpcRequest::Shutdown,
    )
    .expect("shutdown response");
    assert_eq!(shutdown, IpcResponse::ShutdownAccepted);

    let report = server.join().expect("server thread joins");
    assert_eq!(report.requests_served(), 2);
    let _ = std::fs::remove_file(&config_path);
}

#[test]
fn service_host_runs_folder_runtime_tick_before_serving_request() {
    let unique = format!(
        "ffinder-service-host-runtime-test-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time after epoch")
            .as_nanos()
    );
    let pipe = NamedPipeName::new(&unique).expect("pipe name");
    let root_dir = std::env::temp_dir().join(format!("{unique}-root"));
    let config_path = std::env::temp_dir().join(format!("{unique}.ffroots"));
    let _ = std::fs::remove_dir_all(&root_dir);
    let _ = std::fs::remove_file(&config_path);
    std::fs::create_dir_all(&root_dir).expect("root directory exists");
    std::fs::write(root_dir.join("new-report.txt"), "new").expect("file writes");
    std::fs::write(
        &config_path,
        format!(
            "ffinder-folder-roots-v1\nroot\tdocs-root\t{}\nend\n",
            root_dir.to_string_lossy()
        ),
    )
    .expect("config writes");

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
    let mut watcher = ScriptedFolderWatcherRuntime::new(vec![vec![FolderWatcherEvent::new(
        "docs-root",
        FolderRootWatchEventKind::Created,
        root_dir.join("new-report.txt"),
    )]]);
    let mut scheduler = FolderReconciliationScheduler::new(vec!["docs-root".to_owned()], 10);
    let limits = FolderRuntimeTickLimits::new(
        FolderWatcherPollLimits::new(8),
        FolderReconciliationTickLimits::new(8),
    );

    let server = std::thread::spawn(move || {
        run_service_host_request_count_with_folder_runtime(
            config,
            1,
            Some(&mut watcher),
            Some(&mut scheduler),
            limits,
        )
        .expect("service host runs")
    });

    let response = NamedPipeTransport::send_request(
        &pipe,
        ClientIdentity::local_user("S-1-5-21-test"),
        IpcRequest::FolderRoots,
    )
    .expect("folder roots response");

    let IpcResponse::FolderRoots { roots } = response else {
        panic!("expected folder roots response");
    };
    assert_eq!(roots.len(), 1);
    assert_eq!(roots[0].id, "docs-root");
    assert_eq!(roots[0].freshness, FolderRootFreshness::Stale);
    assert_eq!(
        roots[0].detail.as_deref(),
        Some("reconciliation completed; stale until watcher baseline is active")
    );

    let report = server.join().expect("server thread joins");
    assert_eq!(report.requests_served(), 1);

    let _ = std::fs::remove_file(config_path);
    let _ = std::fs::remove_dir_all(root_dir);
}

#[cfg(windows)]
#[test]
fn second_host_cannot_share_a_pipe_or_settings_even_between_connections() {
    let dir = tempfile::tempdir().unwrap();
    let pipe = format!("ffinder-lease-{}", std::process::id());
    let config = |pipe: &str, file: &str| {
        ServiceHostConfig::from_args([
            "host",
            "--pipe",
            pipe,
            "--folder-root-config",
            dir.path().join(file).to_str().unwrap(),
        ])
        .unwrap()
    };
    let first = config(&pipe, "main");
    let stop = StopSignal::new().unwrap();
    let signal = stop.clone();
    let host = std::thread::spawn(move || {
        run_service_host_until_shutdown(first, ShutdownPolicy::Deny, &signal)
    });
    let name = NamedPipeName::new(&pipe).unwrap();
    NamedPipeTransport::send_request(&name, ClientIdentity::service(), IpcRequest::Status).unwrap();
    let mut rejected = Vec::new();
    for contender in [
        config(&pipe, "other"),
        config(&format!("{pipe}-other"), "main"),
    ] {
        let signal = StopSignal::new().unwrap();
        let other_stop = signal.clone();
        let other = std::thread::spawn(move || {
            run_service_host_until_shutdown(contender, ShutdownPolicy::Deny, &other_stop)
        });
        std::thread::sleep(std::time::Duration::from_millis(150));
        signal.signal();
        rejected.push(other.join().unwrap().is_err());
    }
    stop.signal();
    host.join().unwrap().unwrap();
    assert_eq!(rejected, [true, true]);
    let stopped = StopSignal::new().unwrap();
    stopped.signal();
    run_service_host_until_shutdown(config(&pipe, "main"), ShutdownPolicy::Deny, &stopped).unwrap();
}
