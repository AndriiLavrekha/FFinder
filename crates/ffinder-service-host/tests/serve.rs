#[cfg(windows)]
use std::io::Write;
#[cfg(windows)]
use std::sync::{Arc, Barrier};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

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

#[cfg(windows)]
#[test]
fn concurrent_host_limits_overload_status_clients_and_join_after_shutdown() {
    let unique = format!(
        "ffinder-service-host-concurrent-test-{}-{}",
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
        "--max-active-connections",
        "1",
        "--max-queued-requests",
        "1",
    ])
    .expect("config parses");

    let owner_sid = current_process_user_sid().expect("current process user SID");
    let stop = StopSignal::new().expect("stop signal");
    let server_stop = stop.clone();
    let server = std::thread::spawn(move || {
        run_service_host_until_shutdown(
            config,
            ShutdownPolicy::RequireOwnerSid(owner_sid),
            &server_stop,
        )
        .expect("service host runs")
    });

    let baseline_status = send_until_admitted(&pipe, IpcRequest::Status);
    assert!(matches!(baseline_status, IpcResponse::Status(_)));

    let mut slow_client = connect_raw_client(&pipe);
    slow_client
        .write_all(&[4, 0])
        .expect("partial length prefix writes");
    // A second client cannot connect until the acceptor has admitted this
    // partial frame, spawned its worker, and created another pipe instance.
    // That connection ordering is the admission barrier for the one-worker
    // saturation below.

    let client_count = 4;
    let ready = Arc::new(Barrier::new(client_count));
    let clients: Vec<_> = (0..client_count)
        .map(|_| {
            let pipe = pipe.clone();
            let ready = Arc::clone(&ready);
            std::thread::spawn(move || {
                ready.wait();
                NamedPipeTransport::send_request(
                    &pipe,
                    ClientIdentity::local_user("S-1-5-21-test"),
                    IpcRequest::Status,
                )
                .expect("status response")
            })
        })
        .collect();
    let responses: Vec<_> = clients
        .into_iter()
        .map(|client| client.join().expect("status client joins"))
        .collect();

    assert!(
        responses.iter().any(|response| matches!(
            response,
            IpcResponse::Error {
                code: ffinder_ipc::IpcErrorCode::Overloaded,
                ..
            }
        )),
        "one-worker serving reports overload under concurrent status pressure"
    );

    drop(slow_client);
    let resumed_status = send_until_admitted(&pipe, IpcRequest::Status);
    assert!(matches!(resumed_status, IpcResponse::Status(_)));

    let shutdown = send_until_admitted(&pipe, IpcRequest::Shutdown);
    assert_eq!(shutdown, IpcResponse::ShutdownAccepted);
    server.join().expect("host joins after shutdown");
    let _ = std::fs::remove_file(&config_path);
}

#[test]
fn concurrent_host_config_rejects_zero_connection_and_queue_limits() {
    let active_error =
        ServiceHostConfig::from_args(["ffinder-service-host", "--max-active-connections", "0"])
            .expect_err("zero active connections is rejected");
    assert!(active_error.to_string().contains("positive integer"));

    let queue_error =
        ServiceHostConfig::from_args(["ffinder-service-host", "--max-queued-requests", "0"])
            .expect_err("zero queued requests is rejected");
    assert!(queue_error.to_string().contains("positive integer"));
}

#[cfg(windows)]
fn connect_raw_client(pipe: &NamedPipeName) -> std::fs::File {
    let mut last_error = None;
    for _ in 0..100 {
        match std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(pipe.as_str())
        {
            Ok(client) => return client,
            Err(error) => {
                last_error = Some(error);
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
    panic!(
        "raw pipe client could not connect: {}",
        last_error.expect("client attempts produce an I/O error")
    );
}

#[cfg(windows)]
fn send_until_admitted(pipe: &NamedPipeName, request: IpcRequest) -> IpcResponse {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let response = NamedPipeTransport::send_request(
            pipe,
            ClientIdentity::local_user("S-1-5-21-test"),
            request.clone(),
        )
        .expect("framed response");
        if response.error_code() != Some(ffinder_ipc::IpcErrorCode::Overloaded) {
            return response;
        }
        assert!(
            Instant::now() < deadline,
            "request remains overloaded after its partial-frame holder closed"
        );
    }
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
