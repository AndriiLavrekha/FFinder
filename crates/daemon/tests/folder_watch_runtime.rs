use std::path::PathBuf;

use ffinder_core_model::SnapshotGeneration;
use ffinder_daemon::{
    FileNotifyParseError, FolderWatcherEvent, FolderWatcherPollError, FolderWatcherPollLimits,
    ScriptedFolderWatcherRuntime, WindowsFolderWatcherConfig, WindowsFolderWatcherError,
    WindowsFolderWatcherRuntime, dispatch_folder_watcher_poll_once, parse_file_notify_information,
};
use ffinder_ipc::{
    ClientIdentity, FolderRootFreshness, FolderRootStatus, FolderRootWatchEventKind, IpcRequest,
    IpcResponse, ServiceCore, ServiceState,
};

#[test]
fn folder_watcher_runtime_dispatches_polled_events_through_service_core() {
    let service = ServiceCore::new(
        ServiceState::ready(SnapshotGeneration::new(40), vec![r"C:\".to_owned()], vec![])
            .with_folder_roots(vec![FolderRootStatus::fresh("docs-root", "D:/docs")]),
    );
    let mut runtime = ScriptedFolderWatcherRuntime::new(vec![vec![
        FolderWatcherEvent::new(
            "docs-root",
            FolderRootWatchEventKind::Created,
            PathBuf::from("D:/docs/new-report.txt"),
        ),
        FolderWatcherEvent::new(
            "docs-root",
            FolderRootWatchEventKind::Offline,
            PathBuf::from("D:/docs"),
        ),
    ]]);

    let report = dispatch_folder_watcher_poll_once(
        &mut runtime,
        &service,
        ClientIdentity::service(),
        FolderWatcherPollLimits::new(8),
    )
    .expect("watcher poll dispatches");

    assert_eq!(report.events_polled(), 2);
    // The root went offline in this batch, so the earlier targeted change is
    // superseded by a single full reconcile.
    assert_eq!(report.events_applied(), 1);
    assert_eq!(
        report.responses()[0],
        IpcResponse::FolderRootChanged {
            root: FolderRootStatus::offline(
                "docs-root",
                "D:/docs",
                "watcher reported folder root unavailable",
            ),
        }
    );

    let roots = service.handle_request(ClientIdentity::service(), IpcRequest::FolderRoots);
    let IpcResponse::FolderRoots { roots } = roots else {
        panic!("expected folder roots response");
    };
    assert_eq!(roots.len(), 1);
    assert_eq!(roots[0].freshness, FolderRootFreshness::Offline);
}

#[test]
fn an_oversized_poll_marks_affected_roots_stale_because_events_were_dropped() {
    let service = ServiceCore::new(
        ServiceState::ready(SnapshotGeneration::new(41), vec![r"C:\".to_owned()], vec![])
            .with_folder_roots(vec![FolderRootStatus::fresh("docs-root", "D:/docs")]),
    );
    let mut runtime = ScriptedFolderWatcherRuntime::new(vec![vec![
        FolderWatcherEvent::new(
            "docs-root",
            FolderRootWatchEventKind::Created,
            PathBuf::from("D:/docs/one.txt"),
        ),
        FolderWatcherEvent::new(
            "docs-root",
            FolderRootWatchEventKind::Modified,
            PathBuf::from("D:/docs/two.txt"),
        ),
    ]]);

    let report = dispatch_folder_watcher_poll_once(
        &mut runtime,
        &service,
        ClientIdentity::service(),
        FolderWatcherPollLimits::new(1),
    )
    .expect("an oversized poll recovers rather than failing");

    // Exactly one request per affected root, not one per dropped event.
    assert_eq!(report.events_polled(), 2);
    assert_eq!(report.events_applied(), 1);

    let roots = service.handle_request(ClientIdentity::service(), IpcRequest::FolderRoots);
    let IpcResponse::FolderRoots { roots } = roots else {
        panic!("expected folder roots response");
    };
    // Leaving the root Fresh would claim freshness we cannot back up: the
    // events beyond the limit were never seen.
    assert_eq!(roots[0].freshness, FolderRootFreshness::Stale);
}

#[test]
fn a_zero_event_limit_is_still_rejected_as_a_configuration_error() {
    let service = ServiceCore::new(ServiceState::ready(
        SnapshotGeneration::new(41),
        vec![r"C:\".to_owned()],
        vec![],
    ));
    let mut runtime = ScriptedFolderWatcherRuntime::new(vec![vec![]]);

    let error = dispatch_folder_watcher_poll_once(
        &mut runtime,
        &service,
        ClientIdentity::service(),
        FolderWatcherPollLimits::new(0),
    )
    .expect_err("a zero limit is a configuration error");

    assert_eq!(
        error,
        FolderWatcherPollError::InvalidLimit {
            name: "max_events_per_poll",
            value: 0,
        }
    );
}

#[test]
fn repeated_events_for_one_path_cost_a_single_service_request() {
    let service = ServiceCore::new(
        ServiceState::ready(SnapshotGeneration::new(42), vec![r"C:\".to_owned()], vec![])
            .with_folder_roots(vec![FolderRootStatus::fresh("docs-root", "D:/docs")]),
    );
    let burst: Vec<_> = (0..25)
        .map(|_| {
            FolderWatcherEvent::new(
                "docs-root",
                FolderRootWatchEventKind::Modified,
                PathBuf::from("D:/docs/busy.log"),
            )
        })
        .collect();
    let mut runtime = ScriptedFolderWatcherRuntime::new(vec![burst]);

    let report = dispatch_folder_watcher_poll_once(
        &mut runtime,
        &service,
        ClientIdentity::service(),
        FolderWatcherPollLimits::new(64),
    )
    .expect("watcher poll dispatches");

    assert_eq!(report.events_polled(), 25);
    assert_eq!(report.events_applied(), 1);
}

#[test]
fn an_overflow_supersedes_targeted_changes_for_that_root_only() {
    let service = ServiceCore::new(
        ServiceState::ready(SnapshotGeneration::new(43), vec![r"C:\".to_owned()], vec![])
            .with_folder_roots(vec![
                FolderRootStatus::fresh("docs-root", "D:/docs"),
                FolderRootStatus::fresh("media-root", "E:/media"),
            ]),
    );
    let mut runtime = ScriptedFolderWatcherRuntime::new(vec![vec![
        FolderWatcherEvent::new(
            "docs-root",
            FolderRootWatchEventKind::Created,
            PathBuf::from("D:/docs/a.txt"),
        ),
        FolderWatcherEvent::new(
            "docs-root",
            FolderRootWatchEventKind::Overflow,
            PathBuf::from("D:/docs"),
        ),
        FolderWatcherEvent::new(
            "media-root",
            FolderRootWatchEventKind::Created,
            PathBuf::from("E:/media/clip.mp4"),
        ),
    ]]);

    let report = dispatch_folder_watcher_poll_once(
        &mut runtime,
        &service,
        ClientIdentity::service(),
        FolderWatcherPollLimits::new(16),
    )
    .expect("watcher poll dispatches");

    // One request for the overflowed root, one for the healthy root.
    assert_eq!(report.events_polled(), 3);
    assert_eq!(report.events_applied(), 2);
    assert_eq!(
        report.responses()[0],
        IpcResponse::FolderRootChanged {
            root: FolderRootStatus::stale(
                "docs-root",
                "D:/docs",
                "watcher overflow; reconciliation required",
            ),
        }
    );
}

#[test]
fn file_notify_information_parser_maps_actions_to_project_events() {
    let buffer = file_notify_buffer([(28, 1, "new.txt"), (0, 3, "nested\\report.txt")]);

    let events = parse_file_notify_information("docs-root", PathBuf::from("D:/docs"), &buffer)
        .expect("notify buffer parses");

    assert_eq!(
        events,
        vec![
            FolderWatcherEvent::new(
                "docs-root",
                FolderRootWatchEventKind::Created,
                PathBuf::from("D:/docs").join("new.txt"),
            ),
            FolderWatcherEvent::new(
                "docs-root",
                FolderRootWatchEventKind::Modified,
                PathBuf::from("D:/docs").join("nested").join("report.txt"),
            ),
        ]
    );
}

#[test]
fn file_notify_information_parser_rejects_malformed_offsets_and_names() {
    assert_eq!(
        parse_file_notify_information("docs-root", PathBuf::from("D:/docs"), &[0; 11]).unwrap_err(),
        FileNotifyParseError::TruncatedHeader { offset: 0 }
    );

    let bad_offset = file_notify_buffer([(7, 1, "new.txt")]);
    assert_eq!(
        parse_file_notify_information("docs-root", PathBuf::from("D:/docs"), &bad_offset)
            .unwrap_err(),
        FileNotifyParseError::InvalidNextEntryOffset {
            offset: 0,
            next_entry_offset: 7,
        }
    );

    let mut bad_utf16 = Vec::new();
    bad_utf16.extend_from_slice(&0_u32.to_le_bytes());
    bad_utf16.extend_from_slice(&1_u32.to_le_bytes());
    bad_utf16.extend_from_slice(&2_u32.to_le_bytes());
    bad_utf16.extend_from_slice(&0xD800_u16.to_le_bytes());
    assert_eq!(
        parse_file_notify_information("docs-root", PathBuf::from("D:/docs"), &bad_utf16)
            .unwrap_err(),
        FileNotifyParseError::InvalidUtf16Name { offset: 0 }
    );
}

#[test]
fn windows_folder_watcher_config_rejects_zero_buffer_size() {
    let error = WindowsFolderWatcherConfig::new("docs-root", PathBuf::from("D:/docs"), true, 0)
        .unwrap_err();

    assert_eq!(
        error,
        WindowsFolderWatcherError::InvalidBufferSize {
            buffer_size_bytes: 0,
        }
    );
}

#[test]
fn windows_folder_watcher_config_records_project_owned_fields() {
    let config = WindowsFolderWatcherConfig::new("docs-root", PathBuf::from("D:/docs"), true, 4096)
        .expect("config is valid");

    assert_eq!(config.root_id(), "docs-root");
    assert_eq!(config.root_path(), &PathBuf::from("D:/docs"));
    assert!(config.watch_subtree());
    assert_eq!(config.buffer_size_bytes(), 4096);
}

#[test]
#[ignore = "manual live Windows watcher smoke; waits for ReadDirectoryChangesW"]
fn live_windows_folder_watcher_runtime_observes_created_file() {
    let root =
        std::env::temp_dir().join(format!("ffinder-live-folder-watch-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("root directory exists");
    let config =
        WindowsFolderWatcherConfig::new("docs-root", root.clone(), true, 16 * 1024).unwrap();
    let mut watcher = WindowsFolderWatcherRuntime::open(config).expect("watcher opens");

    let writer_root = root.clone();
    let writer = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(100));
        std::fs::write(writer_root.join("created.txt"), "content").expect("file writes");
    });
    let events = watcher.poll_once_result().expect("watcher poll succeeds");
    writer.join().expect("writer joins");

    assert!(events.iter().any(|event| {
        event.root_id() == "docs-root"
            && event.kind() == FolderRootWatchEventKind::Created
            && event.path().ends_with("created.txt")
    }));

    let _ = std::fs::remove_dir_all(root);
}

fn file_notify_buffer<const N: usize>(records: [(u32, u32, &str); N]) -> Vec<u8> {
    let mut output = Vec::new();
    for (next_entry_offset, action, name) in records {
        let mut name_bytes = Vec::new();
        for unit in name.encode_utf16() {
            name_bytes.extend_from_slice(&unit.to_le_bytes());
        }
        output.extend_from_slice(&next_entry_offset.to_le_bytes());
        output.extend_from_slice(&action.to_le_bytes());
        output.extend_from_slice(&(name_bytes.len() as u32).to_le_bytes());
        output.extend_from_slice(&name_bytes);
        while output.len() % 4 != 0 {
            output.push(0);
        }
    }
    output
}

#[test]
fn threaded_watcher_poll_returns_immediately_when_no_events() {
    let runtime = ffinder_daemon::ThreadedFolderWatcherRuntime::start_for_roots(vec![])
        .expect("empty threaded watcher starts");
    let started = std::time::Instant::now();
    let events = runtime.poll_available_events(16);
    assert!(events.is_empty());
    assert!(started.elapsed() < std::time::Duration::from_millis(100));
}

#[cfg(windows)]
#[test]
fn threaded_watcher_delivers_create_events_from_live_directory() {
    let root = std::env::temp_dir().join(format!(
        "ffinder-threaded-watch-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system time after epoch")
            .as_nanos()
    ));
    std::fs::create_dir_all(&root).expect("temp root exists");

    let mut runtime = ffinder_daemon::ThreadedFolderWatcherRuntime::start_for_roots(vec![(
        "threaded-root".to_owned(),
        root.clone(),
    )])
    .expect("threaded watcher starts");

    std::fs::write(root.join("created.txt"), b"new").expect("file writes");

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let mut seen = Vec::new();
    while std::time::Instant::now() < deadline {
        seen.extend(runtime.poll_available_events(16));
        if seen.iter().any(|event: &FolderWatcherEvent| {
            event.root_id() == "threaded-root"
                && event.kind() == FolderRootWatchEventKind::Created
                && event.path().ends_with("created.txt")
        }) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(seen.iter().any(|event| {
        event.root_id() == "threaded-root"
            && event.kind() == FolderRootWatchEventKind::Created
            && event.path().ends_with("created.txt")
    }));

    runtime.stop();
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(windows)]
#[test]
fn threaded_watcher_stop_returns_promptly_with_no_events() {
    // The worker must cancel and drain its read even if no file changes.
    let root = std::env::temp_dir().join(format!(
        "ffinder-threaded-stop-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system time after epoch")
            .as_nanos()
    ));
    std::fs::create_dir_all(&root).expect("temp root exists");

    for _ in 0..5 {
        let mut runtime = ffinder_daemon::ThreadedFolderWatcherRuntime::start_for_roots(vec![(
            "quiet-root".to_owned(),
            root.clone(),
        )])
        .expect("threaded watcher starts");
        let started = std::time::Instant::now();
        runtime.stop();
        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "stop must not hang on a quiet root"
        );
    }

    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(windows)]
#[test]
fn unavailable_root_opens_in_background_and_retires_during_recovery() {
    use ffinder_daemon::FolderWatcherRuntime;
    use std::time::{Duration, Instant};
    let missing = std::env::temp_dir().join(format!("ffinder-offline-{}", std::process::id()));
    let mut watcher = ffinder_daemon::ThreadedFolderWatcherRuntime::start_background(
        "missing".into(),
        missing,
        None,
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    while !watcher
        .poll_once()
        .iter()
        .any(|event| event.kind() == FolderRootWatchEventKind::Offline)
    {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
    let started = Instant::now();
    watcher.retire();
    drop(watcher);
    assert!(started.elapsed() < Duration::from_millis(250));
}
