use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ffinder_ipc::{
    ClientIdentity, IpcRequest, IpcResponse, NamedPipeName, NamedPipeTransport, PageSpec,
    SearchRequest, ShutdownPolicy, StopSignal, current_process_user_sid,
};
use ffinder_service_host::{AutonomousLimits, ServiceHostConfig, run_service_host_autonomous};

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
                    sort: None,
                    preferred: Vec::new(),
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
    let _ = std::fs::remove_file(config_path.with_extension("ffroots.health"));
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
                sort: None,
                preferred: Vec::new(),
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
    let _ = std::fs::remove_file(config_path.with_extension("ffroots.health"));
    let _ = std::fs::remove_dir_all(&root_dir);
}

#[cfg(windows)]
#[test]
fn live_edits_scan_watch_remove_and_reuse_a_root_without_restart() {
    use ffinder_daemon::{FolderReconciliationTickLimits, FolderWatcherPollLimits};
    use ffinder_ipc::{IndexingAction, IndexingStatus};
    use ffinder_service_host::FolderRuntimeTickLimits;
    let unique = format!(
        "ffinder-live-edit-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let base = std::env::temp_dir().join(&unique);
    let pipe = NamedPipeName::new(&unique).unwrap();
    let config = ServiceHostConfig::from_args([
        "ffinder-service-host",
        "--pipe",
        &unique,
        "--folder-root-config",
        base.join("config").to_str().unwrap(),
    ])
    .unwrap();
    let limits = AutonomousLimits::new(
        Duration::from_millis(100),
        FolderRuntimeTickLimits::new(
            FolderWatcherPollLimits::new(8),
            FolderReconciliationTickLimits::new(4),
        ),
        10_000,
    );
    let policy = ShutdownPolicy::RequireOwnerSid(current_process_user_sid().unwrap());
    let server = std::thread::spawn(move || {
        run_service_host_autonomous(config, policy, &StopSignal::new().unwrap(), limits).unwrap()
    });
    let send =
        |req| NamedPipeTransport::send_request(&pipe, ClientIdentity::service(), req).unwrap();
    let count = |needle: &str| match send(IpcRequest::Search(SearchRequest {
        query: needle.into(),
        page: PageSpec {
            offset: 0,
            limit: 10,
        },
        cancellation_id: None,
        sort: None,
        preferred: Vec::new(),
    })) {
        IpcResponse::Search { rows, .. } => rows.len(),
        other => panic!("search failed {other:?}"),
    };
    let wait = |needle: &str| {
        let deadline = Instant::now() + Duration::from_secs(5);
        while count(needle) == 0 {
            assert!(Instant::now() < deadline, "missing {needle}");
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    assert!(matches!(send(IpcRequest::Status), IpcResponse::Status(_)));
    for name in ["first", "second"] {
        let dir = base.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        let initial = format!("{name}initial.txt");
        let renamed = format!("{name}renamed.txt");
        std::fs::write(dir.join(&initial), b"").unwrap();
        assert!(matches!(
            send(IpcRequest::FolderRootAdd {
                id: "docs".into(),
                path: dir.to_string_lossy().into_owned()
            }),
            IpcResponse::FolderRootChanged { .. }
        ));
        wait(&initial);
        assert_eq!(
            send(IpcRequest::Indexing(IndexingAction::PauseUntilResumed)),
            IpcResponse::Indexing(IndexingStatus::Manual)
        );
        std::fs::rename(dir.join(&initial), dir.join(&renamed)).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(count(&initial), 1);
        assert_eq!(count(&renamed), 0);
        assert_eq!(
            send(IpcRequest::Indexing(IndexingAction::Resume)),
            IpcResponse::Indexing(IndexingStatus::Running)
        );
        wait(&renamed);
        assert_eq!(count(&initial), 0);
        let edit = |rules| IpcRequest::FolderExclusions {
            id: "docs".into(),
            exclusions: Some(rules),
        };
        assert!(matches!(
            send(edit(vec!["*.txt".into()])),
            IpcResponse::FolderExclusions { .. }
        ));
        assert_eq!(count(&renamed), 0);
        assert!(matches!(
            send(edit(vec![])),
            IpcResponse::FolderExclusions { .. }
        ));
        wait(&renamed);
        assert!(matches!(
            send(IpcRequest::FolderRootRemove { id: "docs".into() }),
            IpcResponse::FolderRootRemoved { .. }
        ));
        assert_eq!(count(&renamed), 0);
    }
    assert_eq!(send(IpcRequest::Shutdown), IpcResponse::ShutdownAccepted);
    server.join().unwrap();
    std::fs::remove_dir_all(base).unwrap();
}

#[cfg(windows)]
#[test]
fn startup_serves_status_before_publishing_a_large_scan() {
    let name = format!("ffinder-startup-{}", std::process::id());
    let base = std::env::temp_dir().join(format!(
        "{name}-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let dir = base.join("root");
    std::fs::create_dir_all(&dir).unwrap();
    for index in 0..1200 {
        std::fs::write(dir.join(format!("project-report-{index}.txt")), b"").unwrap();
    }
    let file = base.join("config");
    std::fs::write(
        &file,
        format!(
            "ffinder-folder-roots-v1\nroot\tdocs\t{}\nend\n",
            dir.display()
        ),
    )
    .unwrap();
    let pipe = NamedPipeName::new(&name).unwrap();
    let config = ServiceHostConfig::from_args([
        "host",
        "--pipe",
        &name,
        "--folder-root-config",
        file.to_str().unwrap(),
    ])
    .unwrap();
    let stop = StopSignal::new().unwrap();
    let server_stop = stop.clone();
    let server = std::thread::spawn(move || {
        run_service_host_autonomous(
            config,
            ShutdownPolicy::Deny,
            &server_stop,
            AutonomousLimits::production(),
        )
        .unwrap()
    });
    let send =
        |req| NamedPipeTransport::send_request(&pipe, ClientIdentity::service(), req).unwrap();
    let IpcResponse::Status(first) = send(IpcRequest::Status) else {
        panic!("missing status")
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    let indexed_generation = loop {
        if let IpcResponse::Search {
            rows, generation, ..
        } = send(IpcRequest::Search(SearchRequest {
            query: "project-report-1199".into(),
            page: PageSpec {
                offset: 0,
                limit: 10,
            },
            cancellation_id: None,
            sort: None,
            preferred: Vec::new(),
        })) && rows.len() == 1
        {
            break generation;
        }
        assert!(Instant::now() < deadline, "startup scan did not publish");
        std::thread::sleep(Duration::from_millis(25));
    };
    let IpcResponse::FolderRoots { roots } = send(IpcRequest::FolderRoots) else {
        panic!("missing coverage")
    };
    stop.signal();
    server.join().unwrap();
    std::fs::remove_dir_all(base).unwrap();
    assert!(first.generation.unwrap() < indexed_generation);
    let detail = roots[0].detail.as_deref().unwrap();
    assert!(
        detail.contains("1200 entries") && detail.contains("last complete scan"),
        "{detail}"
    );
}

#[cfg(windows)]
#[test]
fn restart_keeps_last_success_for_an_offline_root_without_storing_private_paths() {
    let base = tempfile::tempdir().unwrap();
    let dir = base.path().join("sensitive-folder");
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("private.txt"), b"").unwrap();
    let file = base.path().join("roots");
    std::fs::write(
        &file,
        format!(
            "ffinder-folder-roots-v1\nroot\tsensitive-id\t{}\nend\n",
            dir.display()
        ),
    )
    .unwrap();
    let name = format!("ffinder-history-{}", std::process::id());
    let pipe = NamedPipeName::new(&name).unwrap();
    let run = || {
        let config = ServiceHostConfig::from_args([
            "host",
            "--pipe",
            &name,
            "--folder-root-config",
            file.to_str().unwrap(),
        ])
        .unwrap();
        let stop = StopSignal::new().unwrap();
        let signal = stop.clone();
        let server = std::thread::spawn(move || {
            run_service_host_autonomous(
                config,
                ShutdownPolicy::Deny,
                &signal,
                AutonomousLimits::production(),
            )
            .unwrap()
        });
        let deadline = Instant::now() + Duration::from_secs(8);
        let detail = loop {
            let IpcResponse::FolderRoots { roots } = NamedPipeTransport::send_request(
                &pipe,
                ClientIdentity::service(),
                IpcRequest::FolderRoots,
            )
            .unwrap() else {
                panic!("missing roots")
            };
            let text = roots[0].detail.clone().unwrap();
            if !text.contains("scanning") && !text.contains("queued") {
                break text;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(20));
        };
        stop.signal();
        server.join().unwrap();
        detail
    };
    assert!(run().contains("last complete scan"));
    std::fs::rename(&dir, base.path().join("elsewhere")).unwrap();
    let offline = run();
    assert!(
        offline.contains("last complete scan") && offline.contains("1 entry"),
        "{offline}"
    );
    let sidecar = base.path().join("roots.health");
    let stored = std::fs::read_to_string(&sidecar).unwrap();
    assert!(!stored.contains("sensitive") && !stored.contains("private.txt"));
    std::fs::write(&sidecar, b"corrupt").unwrap();
    assert!(!run().contains("last complete scan"));
}

#[cfg(windows)]
#[test]
fn watched_config_directory_settles_despite_different_path_case() {
    let base = tempfile::tempdir().unwrap();
    let config_file = base.path().join("settings");
    let root = base.path().to_string_lossy().to_ascii_uppercase();
    std::fs::write(
        &config_file,
        format!("ffinder-folder-roots-v1\nroot\tdocs\t{root}\nend\n"),
    )
    .unwrap();
    let name = format!("ffinder-config-idle-{}", std::process::id());
    let config = ServiceHostConfig::from_args([
        "host",
        "--pipe",
        &name,
        "--folder-root-config",
        config_file.to_str().unwrap(),
    ])
    .unwrap();
    let pipe = NamedPipeName::new(&name).unwrap();
    let stop = StopSignal::new().unwrap();
    let signal = stop.clone();
    let limits = AutonomousLimits::new(
        Duration::from_millis(75),
        AutonomousLimits::production().tick_limits(),
        1000,
    );
    let server = std::thread::spawn(move || {
        run_service_host_autonomous(config, ShutdownPolicy::Deny, &signal, limits).unwrap()
    });
    let generation = || {
        let IpcResponse::Status(response) =
            NamedPipeTransport::send_request(&pipe, ClientIdentity::service(), IpcRequest::Status)
                .unwrap()
        else {
            panic!("missing status")
        };
        response.generation.unwrap().get()
    };
    let deadline = Instant::now() + Duration::from_secs(5);
    while !base.path().join("settings.health").exists() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(50));
    }
    // A late event may still arrive on a busy computer. Publishing in
    // response to its own files would never leave a quiet period.
    let deadline = Instant::now() + Duration::from_secs(10);
    let settled = loop {
        let before = generation();
        std::thread::sleep(Duration::from_millis(650));
        if generation() == before {
            break true;
        }
        if Instant::now() >= deadline {
            break false;
        }
    };
    stop.signal();
    server.join().unwrap();
    assert!(settled, "the index kept changing without file changes");
}

#[cfg(windows)]
#[test]
fn live_cache_controls_clear_and_disable_without_removing_search_results() {
    use ffinder_ipc::CacheAction;
    let base = tempfile::tempdir().unwrap();
    let dir = base.path().join("corpus");
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("cached.txt"), "fixture").unwrap();
    let file = base.path().join("settings");
    std::fs::write(
        &file,
        format!(
            "ffinder-folder-roots-v1\nroot\tdocs\t{}\nend\n",
            dir.display()
        ),
    )
    .unwrap();
    let cache = ffinder_index_store::folder_cache::FolderCache::beside(&file);
    let name = format!("ffinder-cache-tests-{}", std::process::id());
    let config = ServiceHostConfig::from_args([
        "host",
        "--pipe",
        &name,
        "--folder-root-config",
        file.to_str().unwrap(),
    ])
    .unwrap();
    let pipe = NamedPipeName::new(&name).unwrap();
    let stop = StopSignal::new().unwrap();
    let signal = stop.clone();
    let server = std::thread::spawn(move || {
        run_service_host_autonomous(
            config,
            ShutdownPolicy::Deny,
            &signal,
            AutonomousLimits::production(),
        )
        .unwrap()
    });
    let send =
        |req| NamedPipeTransport::send_request(&pipe, ClientIdentity::service(), req).unwrap();
    let change = |action, enabled| {
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            let response = send(IpcRequest::Cache(action));
            if response
                == (IpcResponse::CacheStatus {
                    enabled,
                    directory: cache.directory().to_string_lossy().into_owned(),
                })
            {
                break;
            }
            assert!(Instant::now() < deadline, "{action:?} failed: {response:?}");
            std::thread::sleep(Duration::from_millis(40));
        }
    };
    change(CacheAction::Status, false);
    change(CacheAction::Enable, true);
    let rebuild = || {
        send(IpcRequest::FolderRootRebuild {
            id: "docs".into(),
            force: true,
        })
    };
    assert!(matches!(rebuild(), IpcResponse::FolderRootRebuilt { .. }));
    assert!(cache.read("docs", 1_000_000).is_ok());
    change(CacheAction::Clear, true);
    assert!(cache.read("docs", 1_000_000).is_err());
    change(CacheAction::Disable, false);
    assert!(matches!(
        rebuild(),
        IpcResponse::FolderRootRebuilt {
            indexed_entries: 1,
            ..
        }
    ));
    assert!(!cache.enabled().unwrap());
    assert!(cache.read("docs", 1_000_000).is_err());
    assert!(
        matches!(send(IpcRequest::Search(SearchRequest{query:"cached.txt".into(),preferred:Vec::new(),page:PageSpec{offset:0,limit:10},cancellation_id:None,sort:None})),IpcResponse::Search{rows,..} if rows.len()==1)
    );
    stop.signal();
    server.join().unwrap();
}

#[cfg(windows)]
#[test]
fn file_and_folder_edits_are_published_by_the_wake_signal_without_a_full_scan() {
    use ffinder_daemon::FolderReconciliationTickLimits;
    use ffinder_service_host::FolderRuntimeTickLimits;

    let base = tempfile::tempdir().unwrap();
    let root = base.path().join("root");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("first.txt"), "1").unwrap();
    let roots = base.path().join("roots");
    std::fs::write(
        &roots,
        format!(
            "ffinder-folder-roots-v1\nroot\tedits\t{}\nend\n",
            root.display()
        ),
    )
    .unwrap();
    let name = format!("ffinder-patch-test-{}", std::process::id());
    let pipe = NamedPipeName::new(&name).unwrap();
    let config = ServiceHostConfig::from_args([
        "host",
        "--pipe",
        &name,
        "--folder-root-config",
        roots.to_str().unwrap(),
    ])
    .unwrap();
    // No tick or scheduled scan is due during this test.
    let limits = AutonomousLimits::new(
        Duration::from_secs(60),
        FolderRuntimeTickLimits::new(
            AutonomousLimits::production().tick_limits().watcher(),
            FolderReconciliationTickLimits::new(8),
        ),
        10_000,
    );
    let stop = StopSignal::new().unwrap();
    let signal = stop.clone();
    let server = std::thread::spawn(move || {
        run_service_host_autonomous(config, ShutdownPolicy::Deny, &signal, limits).unwrap()
    });
    let send = |request| {
        NamedPipeTransport::send_request(&pipe, ClientIdentity::service(), request).unwrap()
    };
    let visible = |query: &str| {
        let IpcResponse::Search { rows, .. } = send(IpcRequest::Search(SearchRequest {
            query: query.to_owned(),
            page: PageSpec {
                offset: 0,
                limit: 10,
            },
            cancellation_id: None,
            sort: None,
            preferred: Vec::new(),
        })) else {
            panic!("expected search results")
        };
        !rows.is_empty()
    };
    let wait_until = |what: &str, done: &mut dyn FnMut() -> bool| {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !done() {
            assert!(Instant::now() < deadline, "timed out: {what}");
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    let status = || {
        let IpcResponse::FolderRoots { mut roots } = send(IpcRequest::FolderRoots) else {
            panic!("expected roots")
        };
        roots.remove(0)
    };
    let detail = || status().detail.unwrap_or_default();
    let fresh = || status().freshness == ffinder_ipc::FolderRootFreshness::Fresh;
    let idle = || {
        let detail = detail();
        detail.contains("last complete scan") && !detail.contains("| scan")
    };

    wait_until("first scan", &mut || visible("first") && idle());
    // The first wake also collects the watcher's Online event, which asks for
    // one catch-up scan. Get past it before measuring.
    std::thread::sleep(Duration::from_millis(500));
    std::fs::write(root.join("second.txt"), "2").unwrap();
    wait_until("catch-up scan", &mut || visible("second") && idle());

    wait_until("up to date", &mut || fresh());
    let scanned = detail();
    std::fs::rename(root.join("second.txt"), root.join("third.txt")).unwrap();
    wait_until("rename", &mut || visible("third") && !visible("second"));
    assert_eq!(detail(), scanned, "a file edit must not start a full scan");

    // More files than waiting paths or separate rows are allowed.
    let made = base.path().join("made");
    for folder in 0..50 {
        let folder = made.join(format!("pack/m{folder}/src"));
        std::fs::create_dir_all(&folder).unwrap();
        for file in 0..100 {
            std::fs::write(folder.join(format!("part{file}.js")), "x").unwrap();
        }
    }
    let count = |query: &str| {
        let IpcResponse::Search { rows, .. } = send(IpcRequest::Search(SearchRequest {
            query: query.to_owned(),
            page: PageSpec {
                offset: 4_999,
                limit: 100,
            },
            cancellation_id: None,
            sort: None,
            preferred: Vec::new(),
        })) else {
            panic!("expected search results")
        };
        rows.len()
    };
    // Another program may still be listing the new folder.
    wait_until("move allowed", &mut || {
        std::fs::rename(&made, root.join("moved-in")).is_ok()
    });
    wait_until("folder moved in", &mut || count("ext:js") == 1);
    // Windows refuses this for a moment while the folder is being listed.
    wait_until("rename allowed", &mut || {
        std::fs::rename(root.join("moved-in"), root.join("renamed")).is_ok()
    });
    wait_until("folder renamed", &mut || {
        count("path:renamed ext:js") == 1 && !visible("moved-in")
    });
    std::fs::remove_dir_all(root.join("renamed")).unwrap();
    wait_until("folder deleted", &mut || !visible("renamed"));
    assert!(visible("third"));
    assert_eq!(
        detail(),
        scanned,
        "folder changes must not start a full scan"
    );

    // A folder that is gone is not up to date.
    assert!(fresh());
    wait_until("folder removed", &mut || {
        std::fs::remove_dir_all(&root).is_ok()
    });
    wait_until("not up to date", &mut || !fresh());

    stop.signal();
    server.join().unwrap();
}
