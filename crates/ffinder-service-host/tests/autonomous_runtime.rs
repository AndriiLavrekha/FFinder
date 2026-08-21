use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ffinder_diagnostics::{DiagnosticEvent, HealthTimelineStore};
use ffinder_ipc::{
    ClientIdentity, IpcRequest, IpcResponse, NamedPipeName, NamedPipeTransport, PageSpec,
    SearchRequest, ShutdownPolicy, StopSignal, current_process_user_sid,
};
use ffinder_service_host::{AutonomousLimits, ServiceHostConfig, run_service_host_autonomous};

#[cfg(windows)]
#[test]
fn autonomous_host_persists_start_and_stop_events_across_restart() {
    let unique = format!(
        "ffinder-health-timeline-test-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time after epoch")
            .as_nanos()
    );
    let state_dir = std::env::temp_dir().join(&unique);
    let config_path = state_dir.join("folder-roots.ffroots");
    let timeline_path = config_path.with_file_name("health-timeline.ffdiag");
    let root_dir = state_dir.join("root");
    let _ = std::fs::remove_file(&config_path);
    let _ = std::fs::remove_file(&timeline_path);
    let _ = std::fs::remove_dir_all(&state_dir);
    std::fs::create_dir_all(&root_dir).expect("temporary root creates");
    std::fs::write(
        &config_path,
        format!(
            "ffinder-folder-roots-v1\nroot\tdiagnostics-root\t{}\nend\n",
            root_dir.to_string_lossy()
        ),
    )
    .expect("folder-root config writes");

    run_autonomous_host_once(&unique, &config_path);
    let first_run = HealthTimelineStore::load(&timeline_path).expect("first timeline loads");
    assert!(
        first_run
            .events()
            .iter()
            .any(DiagnosticEvent::is_service_started)
    );
    assert!(
        first_run
            .events()
            .iter()
            .any(DiagnosticEvent::is_service_stopped)
    );

    run_autonomous_host_once(&unique, &config_path);
    let second_run = HealthTimelineStore::load(&timeline_path).expect("second timeline loads");
    assert!(
        second_run
            .events()
            .iter()
            .filter(|event| event.is_service_started())
            .count()
            >= 2,
        "a second host lifetime retains the first lifecycle history"
    );

    let _ = std::fs::remove_file(&timeline_path);
    let _ = std::fs::remove_file(&config_path);
    let _ = std::fs::remove_dir_all(&state_dir);
}

#[cfg(windows)]
fn run_autonomous_host_once(pipe_name: &str, config_path: &std::path::Path) {
    let config = ServiceHostConfig::from_args([
        "ffinder-service-host",
        "--pipe",
        pipe_name,
        "--folder-root-config",
        config_path.to_str().expect("UTF-8 temporary config path"),
    ])
    .expect("service config parses");
    let stop = StopSignal::new().expect("stop signal");
    let server_stop = stop.clone();
    let server = std::thread::spawn(move || {
        run_service_host_autonomous(
            config,
            ShutdownPolicy::Deny,
            &server_stop,
            AutonomousLimits::for_tests(),
        )
        .expect("autonomous host runs")
    });
    std::thread::sleep(Duration::from_millis(100));
    stop.signal();
    server.join().expect("host thread joins");
}

#[cfg(windows)]
#[test]
fn concurrent_autonomous_host_joins_after_authorized_shutdown() {
    let unique = format!(
        "ffinder-autonomous-concurrent-test-{}-{}",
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
        config_path.to_str().expect("UTF-8 temporary config path"),
        "--max-active-connections",
        "1",
        "--max-queued-requests",
        "1",
    ])
    .expect("service config parses");
    let owner_sid = current_process_user_sid().expect("current process user SID");
    let stop = StopSignal::new().expect("stop signal");
    let server_stop = stop.clone();
    let server = std::thread::spawn(move || {
        run_service_host_autonomous(
            config,
            ShutdownPolicy::RequireOwnerSid(owner_sid),
            &server_stop,
            AutonomousLimits::for_tests(),
        )
        .expect("autonomous host runs")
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
    .expect("authorized shutdown response");
    assert_eq!(shutdown, IpcResponse::ShutdownAccepted);
    server.join().expect("autonomous host joins after shutdown");
    let _ = std::fs::remove_file(&config_path);
}

#[cfg(windows)]
#[test]
fn autonomous_host_records_watcher_start_failure_at_the_host_boundary() {
    let unique = format!(
        "ffinder-watcher-start-failure-test-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time after epoch")
            .as_nanos()
    );
    let state_dir = std::env::temp_dir().join(&unique);
    let config_path = state_dir.join("folder-roots.ffroots");
    let timeline_path = config_path.with_file_name("health-timeline.ffdiag");
    let unavailable_root = state_dir.join("missing");
    let _ = std::fs::remove_file(&config_path);
    let _ = std::fs::remove_file(&timeline_path);
    let _ = std::fs::remove_dir_all(&state_dir);
    std::fs::create_dir_all(&state_dir).expect("temporary state directory creates");
    std::fs::write(
        &config_path,
        format!(
            "ffinder-folder-roots-v1\nroot\tmissing-root\t{}\nend\n",
            unavailable_root.to_string_lossy()
        ),
    )
    .expect("folder-root config writes");

    run_autonomous_host_once(&unique, &config_path);
    let timeline = HealthTimelineStore::load(&timeline_path).expect("timeline loads");
    assert!(
        timeline.events().iter().any(|event| {
            event.kind() == ffinder_diagnostics::DiagnosticEventKind::WatcherFailed
        })
    );

    let _ = std::fs::remove_file(&timeline_path);
    let _ = std::fs::remove_file(&config_path);
    let _ = std::fs::remove_dir_all(&state_dir);
}

#[cfg(windows)]
#[test]
fn autonomous_host_lifecycle_continues_when_the_timeline_target_is_unwritable() {
    let unique = format!(
        "ffinder-unwritable-timeline-test-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time after epoch")
            .as_nanos()
    );
    let state_dir = std::env::temp_dir().join(&unique);
    let config_path = state_dir.join("folder-roots.ffroots");
    let timeline_path = state_dir.join("health-timeline.ffdiag");
    let root_dir = state_dir.join("root");
    let _ = std::fs::remove_dir_all(&state_dir);
    std::fs::create_dir_all(&root_dir).expect("temporary root creates");
    std::fs::write(root_dir.join("timeline-target-indexed.txt"), b"indexed")
        .expect("indexed root file writes");
    std::fs::create_dir(&timeline_path).expect("timeline target directory creates");
    std::fs::write(
        &config_path,
        format!(
            "ffinder-folder-roots-v1\nroot\tdiagnostics-root\t{}\nend\n",
            root_dir.to_string_lossy()
        ),
    )
    .expect("folder-root config writes");

    let pipe = NamedPipeName::new(&unique).expect("pipe name");
    let config = ServiceHostConfig::from_args([
        "ffinder-service-host",
        "--pipe",
        &unique,
        "--folder-root-config",
        config_path.to_str().expect("UTF-8 temporary config path"),
    ])
    .expect("service config parses");
    let stop = StopSignal::new().expect("stop signal");
    let server_stop = stop.clone();
    let limits = AutonomousLimits::new(
        Duration::from_millis(100),
        ffinder_service_host::FolderRuntimeTickLimits::new(
            ffinder_daemon::FolderWatcherPollLimits::new(8),
            ffinder_daemon::FolderReconciliationTickLimits::new(8),
        ),
        10_000,
    );
    let server = std::thread::spawn(move || {
        run_service_host_autonomous(config, ShutdownPolicy::Deny, &server_stop, limits)
            .expect("autonomous host runs")
    });

    let deadline = Instant::now() + Duration::from_secs(5);
    let mut indexed = false;
    while Instant::now() < deadline {
        let response = NamedPipeTransport::send_request(
            &pipe,
            ClientIdentity::local_user("S-1-5-21-test"),
            IpcRequest::Search(SearchRequest {
                query: "timeline-target-indexed".to_owned(),
                page: PageSpec {
                    offset: 0,
                    limit: 10,
                },
                cancellation_id: None,
            }),
        );
        if let Ok(IpcResponse::Search { rows, .. }) = response
            && !rows.is_empty()
        {
            indexed = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(
        indexed,
        "configured-root indexing continues when diagnostics persistence is unavailable"
    );
    stop.signal();
    server.join().expect("host thread joins");

    assert!(
        timeline_path.is_dir(),
        "failed diagnostics writes do not alter the target"
    );
    let _ = std::fs::remove_dir_all(&state_dir);
}

#[cfg(windows)]
#[test]
fn autonomous_service_indexes_newly_created_files_and_recovers_on_restart() {
    let unique = format!(
        "ffinder-autonomous-test-{}-{}",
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
    std::fs::write(
        &config_path,
        format!(
            "ffinder-folder-roots-v1\nroot\tauto-root\t{}\nend\n",
            root_dir.to_string_lossy()
        ),
    )
    .expect("config writes");

    let owner_sid = current_process_user_sid().expect("current process user SID");

    let make_config = || {
        ServiceHostConfig::from_args([
            "ffinder-service-host",
            "--pipe",
            &unique,
            "--folder-root-config",
            config_path.to_str().expect("utf-8 temp path"),
        ])
        .expect("config parses")
    };

    let search_until_found = |needle: &str, deadline: Duration| -> bool {
        let deadline = Instant::now() + deadline;
        while Instant::now() < deadline {
            let response = NamedPipeTransport::send_request(
                &pipe,
                ClientIdentity::local_user("S-1-5-21-test"),
                IpcRequest::Search(SearchRequest {
                    query: needle.to_owned(),
                    page: PageSpec {
                        offset: 0,
                        limit: 10,
                    },
                    cancellation_id: None,
                }),
            );
            if let Ok(IpcResponse::Search { rows, .. }) = response
                && !rows.is_empty()
            {
                return true;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        false
    };

    let shutdown = |expect: &str| {
        let response = NamedPipeTransport::send_request(
            &pipe,
            ClientIdentity::local_user("S-1-5-21-test"),
            IpcRequest::Shutdown,
        )
        .expect(expect);
        assert_eq!(response, IpcResponse::ShutdownAccepted);
    };

    // First run: the watcher plus scheduled reconciliation must incorporate a
    // file created while the service is live.
    let stop = StopSignal::new().expect("stop signal");
    let server_stop = stop.clone();
    let policy = ShutdownPolicy::RequireOwnerSid(owner_sid.clone());
    let config = make_config();
    let server = std::thread::spawn(move || {
        run_service_host_autonomous(config, policy, &server_stop, AutonomousLimits::for_tests())
            .expect("autonomous service runs")
    });

    // Wait until the service is serving before creating the file, so the
    // startup forced reconcile cannot be what indexes it: the live watcher
    // plus scheduled reconciliation must incorporate it.
    let status = NamedPipeTransport::send_request(
        &pipe,
        ClientIdentity::local_user("S-1-5-21-test"),
        IpcRequest::Status,
    )
    .expect("status response while running");
    assert!(matches!(status, IpcResponse::Status(_)));

    std::fs::write(root_dir.join("created-one.txt"), b"one").expect("first file writes");
    assert!(
        search_until_found("created-one", Duration::from_secs(15)),
        "live-created file must become searchable"
    );

    shutdown("first shutdown response");
    let report = server.join().expect("server thread joins");
    assert!(report.requests_served() >= 1);

    // Second run: a file created while the service was stopped must appear
    // after restart through the startup forced reconcile.
    std::fs::write(root_dir.join("created-two.txt"), b"two").expect("second file writes");

    let stop = StopSignal::new().expect("second stop signal");
    let server_stop = stop.clone();
    let policy = ShutdownPolicy::RequireOwnerSid(owner_sid);
    let config = make_config();
    let server = std::thread::spawn(move || {
        run_service_host_autonomous(config, policy, &server_stop, AutonomousLimits::for_tests())
            .expect("restarted autonomous service runs")
    });

    assert!(
        search_until_found("created-two", Duration::from_secs(15)),
        "file created during downtime must become searchable after restart"
    );

    shutdown("second shutdown response");
    let report = server.join().expect("restarted server thread joins");
    assert!(report.requests_served() >= 1);

    let _ = std::fs::remove_file(&config_path);
    let _ = std::fs::remove_dir_all(&root_dir);
}

#[cfg(windows)]
#[test]
fn watcher_events_trigger_prompt_reconcile_despite_long_schedule() {
    use ffinder_daemon::{FolderReconciliationTickLimits, FolderWatcherPollLimits};
    use ffinder_service_host::FolderRuntimeTickLimits;

    let unique = format!(
        "ffinder-prompt-reconcile-test-{}-{}",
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
    std::fs::write(
        &config_path,
        format!(
            "ffinder-folder-roots-v1\nroot\tprompt-root\t{}\nend\n",
            root_dir.to_string_lossy()
        ),
    )
    .expect("config writes");

    let owner_sid = current_process_user_sid().expect("current process user SID");
    let config = ServiceHostConfig::from_args([
        "ffinder-service-host",
        "--pipe",
        &unique,
        "--folder-root-config",
        config_path.to_str().expect("utf-8 temp path"),
    ])
    .expect("config parses");

    // Production-like schedule: the periodic reconciliation is effectively
    // never due during this test, so only event-driven prompt reconciliation
    // can make a newly created file searchable.
    let limits = ffinder_service_host::AutonomousLimits::new(
        Duration::from_millis(100),
        FolderRuntimeTickLimits::new(
            FolderWatcherPollLimits::new(8),
            FolderReconciliationTickLimits::new(8),
        ),
        10_000,
    );

    let stop = StopSignal::new().expect("stop signal");
    let server_stop = stop.clone();
    let policy = ShutdownPolicy::RequireOwnerSid(owner_sid);
    let server = std::thread::spawn(move || {
        run_service_host_autonomous(config, policy, &server_stop, limits)
            .expect("autonomous service runs")
    });

    let status = NamedPipeTransport::send_request(
        &pipe,
        ClientIdentity::local_user("S-1-5-21-test"),
        IpcRequest::Status,
    )
    .expect("status response while running");
    assert!(matches!(status, IpcResponse::Status(_)));

    // Let the scheduler's first due tick (tick 0) pass before creating the
    // file, so neither the startup forced reconcile nor the first scheduled
    // reconcile can index it: only event-driven prompt reconciliation can.
    std::thread::sleep(Duration::from_millis(600));
    std::fs::write(root_dir.join("prompt-target.txt"), b"now").expect("file writes");

    let deadline = Instant::now() + Duration::from_secs(10);
    let mut found = false;
    while Instant::now() < deadline {
        let response = NamedPipeTransport::send_request(
            &pipe,
            ClientIdentity::local_user("S-1-5-21-test"),
            IpcRequest::Search(SearchRequest {
                query: "prompt-target".to_owned(),
                page: PageSpec {
                    offset: 0,
                    limit: 10,
                },
                cancellation_id: None,
            }),
        );
        if let Ok(IpcResponse::Search { rows, .. }) = response
            && !rows.is_empty()
        {
            found = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    assert!(
        found,
        "a file created while running must become searchable promptly via event-driven reconcile"
    );

    let shutdown = NamedPipeTransport::send_request(
        &pipe,
        ClientIdentity::local_user("S-1-5-21-test"),
        IpcRequest::Shutdown,
    )
    .expect("shutdown response");
    assert_eq!(shutdown, IpcResponse::ShutdownAccepted);
    server.join().expect("server thread joins");

    let _ = std::fs::remove_file(&config_path);
    let _ = std::fs::remove_dir_all(&root_dir);
}
