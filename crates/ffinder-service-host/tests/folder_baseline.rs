//! Opt-in live Windows measurement. Timings are observations, not CI limits.
#![cfg(windows)]

use ffinder_ipc::{
    ClientIdentity, IpcRequest, IpcResponse, NamedPipeName, NamedPipeTransport, PageSpec,
    SearchRequest, ShutdownPolicy, StopSignal,
};
use ffinder_service_host::{AutonomousLimits, ServiceHostConfig, run_service_host_autonomous};
use std::time::{Duration, Instant};

fn p95(samples: &mut [u128]) -> u128 {
    samples.sort_unstable();
    samples[(samples.len() * 95).div_ceil(100) - 1]
}

#[test]
#[ignore = "creates and cleans up 100,000 temporary files and measures local named-pipe latency"]
fn local_folder_baseline() {
    let base = tempfile::tempdir().unwrap();
    let dir = base.path().join("corpus");
    std::fs::create_dir(&dir).unwrap();
    for i in 0..100_000 {
        std::fs::File::create(dir.join(format!("report-{i:05}.txt"))).unwrap();
    }
    let file = base.path().join("roots");
    std::fs::write(
        &file,
        format!(
            "ffinder-folder-roots-v1\nroot\tbench\t{}\nend\n",
            dir.display()
        ),
    )
    .unwrap();
    let name = format!("ffinder-baseline-{}", std::process::id());
    let pipe = NamedPipeName::new(&name).unwrap();
    let config = ServiceHostConfig::from_args([
        "host",
        "--pipe",
        &name,
        "--folder-root-config",
        file.to_str().unwrap(),
    ])
    .unwrap();
    let restart_config = config.clone();
    ffinder_index_store::folder_cache::FolderCache::beside(&file)
        .enable()
        .unwrap();
    let stop = StopSignal::new().unwrap();
    let signal = stop.clone();
    let start = Instant::now();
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
    assert!(matches!(send(IpcRequest::Status), IpcResponse::Status(_)));
    println!("status_ms={}", start.elapsed().as_millis());
    let query = |term: &str| {
        let now = Instant::now();
        let IpcResponse::Search { rows, .. } = send(IpcRequest::Search(SearchRequest {
            query: term.to_owned(),
            page: PageSpec {
                offset: 0,
                limit: 50,
            },
            cancellation_id: None,
            sort: None,
            preferred: Vec::new(),
        })) else {
            panic!("expected search response")
        };
        (rows.len(), now.elapsed().as_micros())
    };
    while query("report-99999").0 == 0 {
        assert!(start.elapsed() < Duration::from_secs(180));
        std::thread::sleep(Duration::from_millis(100));
    }
    println!("initial_index_ms={}", start.elapsed().as_millis());
    let mut warm = Vec::new();
    for _ in 0..50 {
        let (count, elapsed) = query("report-54321");
        assert_eq!(count, 1);
        warm.push(elapsed);
    }
    println!("warm_us={warm:?}");
    println!("warm_p95_us={}", p95(&mut warm));
    let refresh = Instant::now();
    std::fs::rename(dir.join("report-99999.txt"), dir.join("renamed-target.txt")).unwrap();
    let mut during = Vec::new();
    while query("renamed-target").0 == 0 {
        let (count, elapsed) = query("report-54321");
        assert_eq!(count, 1);
        during.push(elapsed);
        assert!(refresh.elapsed() < Duration::from_secs(180));
        std::thread::sleep(Duration::from_millis(100));
    }
    println!("rename_visible_ms={}", refresh.elapsed().as_millis());
    assert_eq!(query("report-99999").0, 0);
    println!("refresh_search_us={during:?}");
    if !during.is_empty() {
        println!("refresh_p95_us={}", p95(&mut during));
    }
    // The first rename lands in the watcher's one-time catch-up scan. Measure
    // ordinary edits after it, and show whether any of them caused a scan.
    let detail = || {
        let IpcResponse::FolderRoots { roots } = send(IpcRequest::FolderRoots) else {
            panic!("missing diagnostics")
        };
        roots[0].detail.clone().unwrap_or_default()
    };
    while detail().contains("| scan") {
        assert!(refresh.elapsed() < Duration::from_secs(180));
        std::thread::sleep(Duration::from_millis(50));
    }
    let before = detail();
    let mut settled = Vec::new();
    for i in 0..5 {
        let old = format!("report-{i:05}");
        let new = format!("settled-{i:05}");
        let edit = Instant::now();
        std::fs::rename(
            dir.join(format!("{old}.txt")),
            dir.join(format!("{new}.txt")),
        )
        .unwrap();
        while query(&new).0 == 0 || query(&old).0 != 0 {
            assert!(edit.elapsed() < Duration::from_secs(180));
            std::thread::sleep(Duration::from_millis(10));
        }
        settled.push(edit.elapsed().as_millis());
    }
    println!("settled_rename_visible_ms={settled:?}");
    println!("settled_full_scan={}", detail() != before);
    // Shaped like a package installation: many small folders at once.
    let visible_after = |change: &dyn Fn(), term: &str, wanted: bool| {
        let before = detail();
        let now = Instant::now();
        change();
        let changed = now.elapsed().as_millis();
        while (query(term).0 > 0) != wanted || detail().contains("| scan") {
            assert!(now.elapsed() < Duration::from_secs(180));
            std::thread::sleep(Duration::from_millis(20));
        }
        let visible = now.elapsed().as_millis();
        (changed, visible - changed, detail() != before)
    };
    let modules = dir.join("modules");
    let install = || {
        for i in 0..2_000 {
            let folder = modules.join(format!("group{}/pack{i}", i % 40));
            std::fs::create_dir_all(&folder).unwrap();
            for file in 0..10 {
                std::fs::write(folder.join(format!("part{file}.js")), "x").unwrap();
            }
        }
        std::fs::write(modules.join("installed.lock"), "x").unwrap();
    };
    println!("change: (change_ms, visible_after_ms, full_scan)");
    println!(
        "install={:?}",
        visible_after(&install, "installed.lock", true)
    );
    let moved = dir.join("moved");
    let rename = || std::fs::rename(&modules, &moved).unwrap();
    println!(
        "rename={:?}",
        visible_after(&rename, "path:moved installed.lock", true)
    );
    assert_eq!(query("path:modules").0, 0);
    let delete = || std::fs::remove_dir_all(&moved).unwrap();
    println!("delete={:?}", visible_after(&delete, "path:moved", false));
    let IpcResponse::FolderRoots { roots } = send(IpcRequest::FolderRoots) else {
        panic!("missing diagnostics")
    };
    println!("coverage={:?}", roots[0].detail);
    assert!(
        roots[0]
            .detail
            .as_deref()
            .unwrap()
            .contains("last complete scan")
    );
    // The first file above the original ceiling must now be searchable.
    std::fs::File::create(dir.join("extra.txt")).unwrap();
    let IpcResponse::FolderRootRebuilt {
        root,
        indexed_entries,
        ..
    } = send(IpcRequest::FolderRootRebuild {
        id: "bench".into(),
        force: true,
    })
    else {
        panic!("expected rebuild response")
    };
    assert_eq!(indexed_entries, 100_001);
    assert!(!root.detail.as_deref().unwrap().contains("partial coverage"));
    assert_eq!(query("extra.txt").0, 1);
    let IpcResponse::FolderRoots { roots } = send(IpcRequest::FolderRoots) else {
        panic!("missing diagnostics")
    };
    let detail = roots[0].detail.as_deref().unwrap();
    assert!(detail.contains("100001 entries"), "{detail}");
    println!("entries=100001 partial=false extra_searchable=true");
    let shutdown = Instant::now();
    stop.signal();
    server.join().unwrap();
    println!("stop_ms={}", shutdown.elapsed().as_millis());
    std::fs::rename(dir.join("extra.txt"), dir.join("changed-offline.txt")).unwrap();
    let stop = StopSignal::new().unwrap();
    let signal = stop.clone();
    let restart = Instant::now();
    let server = std::thread::spawn(move || {
        run_service_host_autonomous(
            restart_config,
            ShutdownPolicy::Deny,
            &signal,
            AutonomousLimits::production(),
        )
        .unwrap()
    });
    while query("report-54321").0 == 0 {
        assert!(restart.elapsed() < Duration::from_secs(180));
        std::thread::sleep(Duration::from_millis(20));
    }
    let restored = restart.elapsed();
    let IpcResponse::FolderRoots { roots } = send(IpcRequest::FolderRoots) else {
        panic!("missing root status")
    };
    println!(
        "restart_search_ms={} status={:?}",
        restored.as_millis(),
        roots[0].detail
    );
    assert!(roots[0].detail.as_deref().unwrap().contains("cached"));
    while query("changed-offline").0 == 0 {
        assert!(restart.elapsed() < Duration::from_secs(180));
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(query("extra.txt").0, 0);
    println!("offline_change_ms={}", restart.elapsed().as_millis());
    stop.signal();
    server.join().unwrap();
}
