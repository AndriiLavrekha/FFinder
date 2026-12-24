//! Run the real service process against a disposable profile and private test pipe.
#![cfg(windows)]

mod common;
use common::{Host, executable};
use ffinder_ipc::{IpcRequest, IpcResponse, NamedPipeName, PageSpec, SearchRequest};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

impl Host {
    fn wait_for_inventory(&self, roots: &[&Path]) {
        let expected: BTreeSet<_> = roots
            .iter()
            .flat_map(|dir| fs::read_dir(dir).unwrap())
            .map(|entry| entry.unwrap().path().to_string_lossy().replace('\\', "/"))
            .collect();
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let response = self.request(IpcRequest::Search(SearchRequest {
                query: "type:file".into(),
                page: PageSpec {
                    offset: 0,
                    limit: 500,
                },
                cancellation_id: None,
                sort: None,
                preferred: Vec::new(),
            }));
            let IpcResponse::Search {
                rows,
                next_offset: None,
                ..
            } = response
            else {
                panic!("incomplete results")
            };
            let paths: BTreeSet<_> = rows.iter().map(|row| row.path().to_owned()).collect();
            assert_eq!(rows.len(), paths.len(), "duplicate rows after recovery");
            if paths == expected {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "missing: {:?}, obsolete: {:?}",
                expected.difference(&paths),
                paths.difference(&expected)
            );
            std::thread::sleep(Duration::from_millis(40));
        }
    }

    fn terminate(mut self) {
        assert!(self.child.try_wait().unwrap().is_none());
        self.child.kill().unwrap();
        assert!(!self.child.wait().unwrap().success());
    }
}

#[test]
fn setup_commits_locations_and_exclusions_together_across_restart() {
    let profile = tempfile::tempdir().unwrap();
    let base = profile.path();
    let pipe = NamedPipeName::new(format!("ffinder-setup-{}", std::process::id())).unwrap();
    let host = Host::start(base, &pipe);
    let mut paths = vec![];
    for name in ["alpha", "beta"] {
        let dir = base.join(name);
        fs::create_dir_all(dir.join("Private")).unwrap();
        for path in ["public.txt", "skip.TMP", "Private/secret.txt"] {
            fs::write(dir.join(path), b"fixture").unwrap();
        }
        paths.push(dir.to_str().unwrap().to_owned());
    }
    for (locations, rule) in [
        (vec![paths[0].clone(), "relative".into()], "private"),
        (paths.clone(), "../oops"),
        (
            vec![paths[0].clone(), format!("{}/Private", paths[0])],
            "private",
        ),
    ] {
        assert!(matches!(
            host.request(IpcRequest::FolderSetup {
                paths: locations,
                exclusions: vec![rule.into()]
            }),
            IpcResponse::Error { .. }
        ));
        assert!(
            matches!(host.request(IpcRequest::FolderRoots),IpcResponse::FolderRoots{roots} if roots.is_empty())
        );
    }
    assert!(
        matches!(host.request(IpcRequest::FolderSetup {paths,exclusions:vec!["private".into(),"*.tmp".into()]}),IpcResponse::FolderRoots{roots} if roots.len()==2)
    );
    let verify = |host: &Host| {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let IpcResponse::Search { rows, .. } =
                host.request(IpcRequest::Search(SearchRequest {
                    query: "type:file".into(),
                    page: PageSpec {
                        offset: 0,
                        limit: 10,
                    },
                    cancellation_id: None,
                    sort: None,
                    preferred: Vec::new(),
                }))
            else {
                panic!("search failed")
            };
            assert!(rows.iter().all(|row| row.path().ends_with("/public.txt")));
            if rows.len() == 2 {
                break;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    verify(&host);
    host.shutdown();
    let restarted = Host::start(base, &pipe);
    verify(&restarted);
    restarted.shutdown();
}

#[test]
fn forced_reindex_replaces_cached_rows_and_discards_an_empty_root() {
    let profile = tempfile::tempdir().unwrap();
    let base = profile.path();
    let pipe = NamedPipeName::new(format!("ffinder-reindex-{}", std::process::id())).unwrap();
    assert!(
        executable(base)
            .args(["admin", "cache", "enable"])
            .output()
            .unwrap()
            .status
            .success()
    );
    let cache = base.join("FFinder/folder-roots.ffroots.cache");
    let host = Host::start(base, &pipe);
    let a = base.join("alpha");
    let b = base.join("beta");
    for (id, dir) in [("a", &a), ("b", &b)] {
        fs::create_dir(dir).unwrap();
        fs::write(dir.join("old.txt"), b"before").unwrap();
        assert!(matches!(
            host.request(IpcRequest::FolderRootAdd {
                id: id.into(),
                path: dir.to_string_lossy().into_owned()
            }),
            IpcResponse::FolderRootChanged { .. }
        ));
    }
    host.wait_for_inventory(&[&a, &b]);
    fs::remove_file(a.join("old.txt")).unwrap();
    fs::rename(b.join("old.txt"), b.join("new.txt")).unwrap();
    fs::write(b.join("new.txt"), b"more bytes").unwrap();
    for (id, count) in [("a", 0), ("b", 1)] {
        assert!(
            matches!(host.request(IpcRequest::FolderRootRebuild{id:id.into(),force:true}),IpcResponse::FolderRootRebuilt{indexed_entries,..} if indexed_entries==count)
        );
    }
    let verify = |host: &Host| {
        let IpcResponse::Search { rows, .. } = host.request(IpcRequest::Search(SearchRequest {
            query: "type:file".into(),
            page: PageSpec {
                offset: 0,
                limit: 10,
            },
            cancellation_id: None,
            sort: None,
            preferred: Vec::new(),
        })) else {
            panic!("search failed")
        };
        assert_eq!(rows.len(), 1);
        assert!(rows[0].path().ends_with("/new.txt"));
        assert_eq!(rows[0].metadata().unwrap().size_bytes, 10);
    };
    verify(&host);
    host.shutdown();
    let snapshots: Vec<_> = fs::read_dir(cache)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|p| p.extension().is_some_and(|ext| ext == "ffidx"))
        .collect();
    assert_eq!(snapshots.len(), 1);
    let bytes = fs::read(&snapshots[0]).unwrap();
    assert!(bytes.windows(7).any(|s| s == b"new.txt"));
    assert!(!bytes.windows(7).any(|s| s == b"old.txt"));
    let restarted = Host::start(base, &pipe);
    restarted.wait_for_inventory(&[&a, &b]);
    verify(&restarted);
    restarted.shutdown();
}

#[test]
fn killed_service_recovers_committed_roots_and_converges_after_offline_changes() {
    let profile = tempfile::tempdir().unwrap();
    let base = profile.path();
    let pipe = NamedPipeName::new(format!("ffinder-recovery-{}", std::process::id())).unwrap();
    let config = base.join("FFinder/folder-roots.ffroots");
    let cache = base.join("FFinder/folder-roots.ffroots.cache");
    assert!(
        executable(base)
            .args(["admin", "cache", "enable"])
            .output()
            .unwrap()
            .status
            .success()
    );
    let a = base.join("alpha");
    let b = base.join("beta");
    let roots = [a.as_path(), b.as_path()];
    let host = Host::start(base, &pipe);
    for (id, root) in ["a", "b"].into_iter().zip(roots) {
        fs::create_dir(root).unwrap();
        for index in 0..32 {
            fs::write(root.join(format!("report-{index}.txt")), b"fixture").unwrap();
        }
        assert!(matches!(
            host.request(IpcRequest::FolderRootAdd {
                id: id.into(),
                path: root.to_string_lossy().into_owned()
            }),
            IpcResponse::FolderRootChanged { .. }
        ));
    }
    // Kill immediately after settings acknowledgement, before waiting for a scan.
    host.terminate();
    let original = fs::read(&config).unwrap();
    for cycle in 0..5 {
        fs::rename(
            a.join(format!("report-{cycle}.txt")),
            a.join(format!("renamed-{cycle}.txt")),
        )
        .unwrap();
        fs::remove_file(b.join(format!("report-{cycle}.txt"))).unwrap();
        fs::write(b.join(format!("created-{cycle}.txt")), b"new").unwrap();
        if cycle == 2 {
            let file = fs::read_dir(&cache)
                .unwrap()
                .map(|e| e.unwrap().path())
                .find(|p| p.extension().is_some_and(|ext| ext == "ffidx"))
                .unwrap();
            fs::OpenOptions::new()
                .write(true)
                .open(file)
                .unwrap()
                .set_len(11)
                .unwrap();
        }
        let host = Host::start(base, &pipe);
        host.wait_for_inventory(&roots);
        assert_eq!(fs::read(&config).unwrap(), original);
        host.terminate();
    }
    let host = Host::start(base, &pipe);
    assert!(matches!(
        host.request(IpcRequest::FolderRootRemove { id: "b".into() }),
        IpcResponse::FolderRootRemoved { .. }
    ));
    host.terminate();
    let host = Host::start(base, &pipe);
    host.wait_for_inventory(&[&a]);
    let IpcResponse::FolderRoots { roots } = host.request(IpcRequest::FolderRoots) else {
        panic!("missing roots")
    };
    assert_eq!(roots.len(), 1);
    assert_eq!(roots[0].id, "a");
    host.shutdown();
    // The index of the remaining folder and its later changes.
    let snapshots: Vec<_> = fs::read_dir(&cache)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "ffidx"))
        .map(|path| fs::read(path).unwrap())
        .collect();
    assert!((1..=2).contains(&snapshots.len()));
    let holds = |bytes: &[u8], name: &[u8]| bytes.windows(name.len()).any(|part| part == name);
    assert!(snapshots.iter().all(|bytes| holds(bytes, b"alpha")));
    assert!(!snapshots.iter().any(|bytes| holds(bytes, b"beta")));
}

#[test]
fn locked_destination_recovers_after_interrupted_publish_clear_and_disable() {
    use ffinder_ipc::{CacheAction, IpcErrorCode};
    use std::os::windows::fs::OpenOptionsExt;
    for operation in ["publish", "clear", "disable"] {
        let profile = tempfile::tempdir().unwrap();
        let base = profile.path();
        let pipe =
            NamedPipeName::new(format!("ffinder-lock-{operation}-{}", std::process::id())).unwrap();
        let cache = base.join("FFinder/folder-roots.ffroots.cache");
        let dir = base.join("documents");
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("before.txt"), b"before").unwrap();
        assert!(
            executable(base)
                .args(["admin", "cache", "enable"])
                .output()
                .unwrap()
                .status
                .success()
        );
        let host = Host::start(base, &pipe);
        let id = "files".to_owned();
        assert!(matches!(
            host.request(IpcRequest::FolderRootAdd {
                id: id.clone(),
                path: dir.to_string_lossy().into_owned()
            }),
            IpcResponse::FolderRootChanged { .. }
        ));
        let rebuild = || {
            host.request(IpcRequest::FolderRootRebuild {
                id: id.clone(),
                force: true,
            })
        };
        assert!(matches!(
            rebuild(),
            IpcResponse::FolderRootRebuilt {
                indexed_entries: 1,
                ..
            }
        ));
        let snapshot = fs::read_dir(&cache)
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| p.extension().is_some_and(|ext| ext == "ffidx"))
            .unwrap();
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&snapshot)
            .unwrap();
        if operation == "publish" {
            fs::rename(dir.join("before.txt"), dir.join("after.txt")).unwrap();
            let IpcResponse::FolderRootRebuilt { root, .. } = rebuild() else {
                panic!("live rebuild failed")
            };
            assert!(root.detail.unwrap().contains("snapshot unavailable"));
            host.wait_for_inventory(&[&dir]);
        } else {
            let action = if operation == "disable" {
                CacheAction::Disable
            } else {
                CacheAction::Clear
            };
            let deadline = Instant::now() + Duration::from_secs(8);
            loop {
                let response = host.request(IpcRequest::Cache(action));
                if response.error_code() == Some(IpcErrorCode::AlreadyExists) {
                    assert!(Instant::now() < deadline);
                    std::thread::sleep(Duration::from_millis(20));
                    continue;
                }
                assert_eq!(response.error_code(), Some(IpcErrorCode::PermissionDenied));
                break;
            }
        }
        host.terminate();
        drop(lock);
        assert!(
            snapshot.exists(),
            "test did not leave an interrupted operation"
        );
        // Start with no accessible root. Cleanup must not rely on a later
        // successful rescan replacing the blocked file.
        fs::rename(&dir, base.join("temporarily-away")).unwrap();
        let restarted = Host::start(base, &pipe);
        assert!(!snapshot.exists(), "{operation} left an obsolete snapshot");
        assert_eq!(fs::read_dir(&cache).unwrap().count(), 0);
        let IpcResponse::CacheStatus { enabled, .. } =
            restarted.request(IpcRequest::Cache(CacheAction::Status))
        else {
            panic!("cache failed to recover")
        };
        assert_eq!(enabled, operation != "disable");
        restarted.wait_for_inventory(&[]);
        restarted.shutdown();
    }
}
