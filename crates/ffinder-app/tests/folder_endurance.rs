//! Opt-in Windows workload. Only the test process generates files and
//! issues queries. Resource samples belong to the separate service child.
#![cfg(windows)]

mod common;
use common::{Host, executable};
use ffinder_ipc::{IpcRequest, IpcResponse, NamedPipeName, PageSpec, SearchRequest};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use std::{fs, thread};

const ROOTS: usize = 9;
const FILES: usize = 24;
type Inventory = BTreeMap<String, u64>;

fn inventory(roots: &[PathBuf], changed_only: bool) -> Inventory {
    roots
        .iter()
        .flat_map(|dir| fs::read_dir(dir).unwrap())
        .map(Result::unwrap)
        .filter(|e| !changed_only || e.file_name().to_string_lossy().starts_with("phasefour-"))
        .map(|e| {
            (
                e.path().to_string_lossy().replace('\\', "/"),
                e.metadata().unwrap().len(),
            )
        })
        .collect()
}

fn search(host: &Host, changed_only: bool) -> Inventory {
    let mut paths = Inventory::new();
    let mut offset = 0;
    let mut generation = None;
    let started = Instant::now();
    loop {
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "inventory did not stabilize"
        );
        let request = IpcRequest::Search(SearchRequest {
            query: if changed_only {
                "phasefour- type:file"
            } else {
                "type:file"
            }
            .into(),
            page: PageSpec { offset, limit: 500 },
            cancellation_id: None,
            sort: None,
            preferred: Vec::new(),
        });
        let IpcResponse::Search {
            rows,
            next_offset,
            generation: current,
            ..
        } = host.request(request)
        else {
            panic!("expected search results")
        };
        // Restart can publish another root between pages. Never compare a
        // mixture of generations with the filesystem inventory.
        if generation.is_some_and(|previous| previous != current) {
            offset = 0;
            generation = None;
            paths.clear();
            continue;
        }
        generation = Some(current);
        for row in rows {
            let size = row.metadata().expect("missing result metadata").size_bytes;
            assert!(
                paths.insert(row.path().replace('\\', "/"), size).is_none(),
                "duplicate search rows"
            );
        }
        let Some(next) = next_offset else {
            return paths;
        };
        assert!(!changed_only && next > offset, "unexpected result page");
        offset = next;
    }
}

fn setting(name: &str, default: usize, max: usize) -> usize {
    let value = std::env::var(name).map_or(default, |s| s.parse().unwrap());
    assert!(value <= max);
    value
}

#[test]
#[ignore = "live multi-root churn and concurrent searches, 60s by default"]
fn folder_endurance() {
    let seconds = setting("FFINDER_SOAK_SECONDS", 60, 86400);
    assert!(seconds > 0);
    let idle = setting("FFINDER_IDLE_SECONDS", 0, 3600);
    let background = setting("FFINDER_STATIC_FILES", 0, 10000);
    let profile = tempfile::tempdir().unwrap();
    let base = profile.path();
    assert!(
        executable(base)
            .args(["admin", "cache", "enable"])
            .output()
            .unwrap()
            .status
            .success()
    );
    let mut config_text = String::from("ffinder-folder-roots-v1\n");
    let mut roots = Vec::new();
    for index in 0..ROOTS {
        let dir = base.join(format!("root-{index}"));
        fs::create_dir(&dir).unwrap();
        for n in 0..background {
            fs::write(dir.join(format!("reference-{n:05}.md")), b"static").unwrap();
        }
        config_text.push_str(&format!("root\tf{index}\t{}\nend\n", dir.display()));
        roots.push(dir);
    }
    fs::write(base.join("FFinder/folder-roots.ffroots"), config_text).unwrap();
    let pipe = NamedPipeName::new(format!("ffinder-endurance-{}", std::process::id())).unwrap();
    let host = Host::start(base, &pipe);
    let pid = host.child.id();
    assert!(search(&host, true).is_empty());
    let start = Instant::now();
    let mut cycles = 0;
    let mut latencies = Vec::new();
    let mut worst = Duration::ZERO;
    println!(
        "phase=start static_files={} process_id={pid}",
        background * ROOTS
    );
    while start.elapsed().as_secs() < seconds as u64 {
        let changed = Instant::now();
        let payload = format!("modified {cycles} {}", "x".repeat(cycles % 31));
        for dir in &roots {
            for i in 0..FILES {
                let target = dir.join(format!("phasefour-{}-{i}.txt", cycles % 2));
                if cycles == 0 {
                    fs::write(&target, b"initial").unwrap();
                } else {
                    let previous = dir.join(format!("phasefour-{}-{i}.txt", (cycles + 1) % 2));
                    if i % 2 == 0 {
                        fs::rename(previous, &target).unwrap();
                    } else {
                        fs::remove_file(previous).unwrap();
                        fs::write(&target, b"new").unwrap();
                    }
                }
                fs::write(&target, &payload).unwrap();
            }
        }
        let expected = inventory(&roots, true);
        assert_eq!(expected.len(), ROOTS * FILES);
        loop {
            let converged = thread::scope(|scope| {
                let clients: Vec<_> = (0..3)
                    .map(|_| {
                        scope.spawn(|| {
                            let now = Instant::now();
                            let paths = search(&host, true);
                            (paths, now.elapsed().as_micros())
                        })
                    })
                    .collect();
                let mut agree = true;
                for client in clients {
                    let (rows, us) = client.join().unwrap();
                    latencies.push(us);
                    agree &= rows == expected;
                }
                agree
            });
            assert!(
                changed.elapsed() < Duration::from_secs(30),
                "cycle {cycles} did not converge within 30 seconds"
            );
            if converged {
                break;
            }
            thread::sleep(Duration::from_millis(250));
        }
        cycles += 1;
        worst = worst.max(changed.elapsed());
        println!(
            "cycle={cycles} elapsed_s={} convergence_ms={} rows={} client_searches={} process_id={pid}",
            start.elapsed().as_secs(),
            changed.elapsed().as_millis(),
            expected.len(),
            latencies.len()
        );
    }
    let idle_start = Instant::now();
    println!("phase=idle idle_s=0 process_id={pid}");
    while idle_start.elapsed().as_secs() < idle as u64 {
        thread::sleep(
            Duration::from_secs(10)
                .min(Duration::from_secs(idle as u64).saturating_sub(idle_start.elapsed())),
        );
        println!(
            "phase=idle idle_s={} process_id={pid}",
            idle_start.elapsed().as_secs()
        );
    }
    let expected = inventory(&roots, false);
    assert_eq!(expected.len(), ROOTS * (background + FILES));
    let actual = search(&host, false);
    assert!(
        actual == expected,
        "inventory mismatch, {} expected, {} returned",
        expected.len(),
        actual.len()
    );
    let shutdown = Instant::now();
    host.shutdown();
    let stop = shutdown.elapsed();
    latencies.sort_unstable();
    let n = latencies.len();
    println!(
        "cycles={cycles} worst_ms={} stop_ms={} searches={n} p95_us={} p99_us={} max_us={} verified_files={}",
        worst.as_millis(),
        stop.as_millis(),
        latencies[(n * 95).div_ceil(100) - 1],
        latencies[(n * 99).div_ceil(100) - 1],
        latencies[n - 1],
        actual.len()
    );
    let snapshots = fs::read_dir(base.join("FFinder/folder-roots.ffroots.cache"))
        .unwrap()
        .map(Result::unwrap)
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "ffidx"))
        .count();
    assert_eq!(snapshots, ROOTS, "incomplete cache after shutdown");
    let restarted = Host::start(base, &pipe);
    let deadline = Instant::now() + Duration::from_secs(30);
    while search(&restarted, false) != expected {
        assert!(Instant::now() < deadline, "restart inventory mismatch");
        thread::sleep(Duration::from_millis(250));
    }
    restarted.shutdown();
    println!(
        "restart_verified_files={} snapshots={snapshots}",
        expected.len()
    );
}
