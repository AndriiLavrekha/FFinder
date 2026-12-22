//! Isolated, opt-in Windows workload. Uses a unique user-only pipe and an
//! empty temporary directory. Does not read the user's configured roots.
#![cfg(windows)]

use ffinder_ipc::{
    ClientIdentity, IpcRequest, IpcResponse, NamedPipeName, NamedPipeTransport, PageSpec,
    SearchRequest, ShutdownPolicy, StopSignal,
};
use ffinder_service_host::{AutonomousLimits, ServiceHostConfig, run_service_host_autonomous};
use std::collections::BTreeSet;
use std::time::{Duration, Instant};
use std::{fs, thread};

const ROOTS: usize = 9;
const FILES: usize = 24;

fn search(pipe: &NamedPipeName) -> BTreeSet<String> {
    let request = IpcRequest::Search(SearchRequest {
        query: "phasefour type:file".into(),
        page: PageSpec {
            offset: 0,
            limit: 500,
        },
        cancellation_id: None,
    });
    let IpcResponse::Search {
        rows,
        next_offset: None,
        ..
    } = NamedPipeTransport::send_request(pipe, ClientIdentity::service(), request).unwrap()
    else {
        panic!("expected a complete result page")
    };
    let paths: BTreeSet<_> = rows
        .iter()
        .map(|row| row.path().replace('\\', "/"))
        .collect();
    assert_eq!(paths.len(), rows.len(), "duplicate search rows");
    paths
}

#[test]
#[ignore = "live multi-root churn and concurrent searches, 60s by default"]
fn folder_endurance() {
    let seconds = std::env::var("FFINDER_SOAK_SECONDS")
        .unwrap_or_else(|_| "60".into())
        .parse::<u64>()
        .unwrap();
    assert!((1..=86400).contains(&seconds));
    let base = tempfile::tempdir().unwrap();
    let mut config_text = String::from("ffinder-folder-roots-v1\n");
    let mut roots = Vec::new();
    for index in 0..ROOTS {
        let dir = base.path().join(format!("root-{index}"));
        fs::create_dir(&dir).unwrap();
        config_text.push_str(&format!("root\tf{index}\t{}\nend\n", dir.display()));
        roots.push(dir);
    }
    let file = base.path().join("config");
    fs::write(&file, config_text).unwrap();
    let name = format!("ffinder-endurance-{}", std::process::id());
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
    let signal = stop.clone();
    let server = thread::spawn(move || {
        run_service_host_autonomous(
            config,
            ShutdownPolicy::Deny,
            &signal,
            AutonomousLimits::production(),
        )
        .unwrap()
    });
    assert!(search(&pipe).is_empty());
    let start = Instant::now();
    let mut cycles = 0;
    let mut requests = 0;
    let mut worst = Duration::ZERO;
    while start.elapsed() < Duration::from_secs(seconds) {
        let changed = Instant::now();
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
                fs::write(&target, b"modified").unwrap();
            }
        }
        let expected: BTreeSet<_> = roots
            .iter()
            .flat_map(|dir| fs::read_dir(dir).unwrap())
            .map(|entry| entry.unwrap().path().to_string_lossy().replace('\\', "/"))
            .collect();
        assert_eq!(expected.len(), ROOTS * FILES);
        loop {
            let converged = thread::scope(|scope| {
                let clients: Vec<_> = (0..3).map(|_| scope.spawn(|| search(&pipe))).collect();
                clients
                    .into_iter()
                    .map(|client| client.join().unwrap())
                    .filter(|rows| rows == &expected)
                    .count()
                    == 3
            });
            requests += 3;
            if converged {
                break;
            }
            assert!(
                changed.elapsed() < Duration::from_secs(30),
                "cycle {cycles} did not converge"
            );
            thread::sleep(Duration::from_millis(250));
        }
        cycles += 1;
        worst = worst.max(changed.elapsed());
        println!(
            "cycle={cycles} elapsed_s={} convergence_ms={} rows={} client_searches={requests} process_id={}",
            start.elapsed().as_secs(),
            changed.elapsed().as_millis(),
            expected.len(),
            std::process::id()
        );
    }
    let shutdown = Instant::now();
    stop.signal();
    server.join().unwrap();
    println!(
        "cycles={cycles} worst_ms={} stop_ms={} searches={requests}",
        worst.as_millis(),
        shutdown.elapsed().as_millis()
    );
}
