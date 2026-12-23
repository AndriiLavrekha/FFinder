use std::fs;
use std::path::{Path, PathBuf};

use ffinder_core_model::{ItemId, SnapshotGeneration};
use ffinder_folder_index::{
    ChangedPaths, FolderRootConfig, FolderRootId, FolderRule, FolderScanCancellation,
    FolderScanOptions, recheck_folders, recheck_paths, scan_folder_root,
};
use ffinder_query_engine::{
    CancellationToken, FolderPatch, PageRequest, PathCheck, QueryEngine, evaluate_query,
    parse_query,
};

fn config(root: &Path) -> FolderRootConfig {
    FolderRootConfig::new(FolderRootId::new("r").unwrap(), root.to_path_buf())
}

/// Reports every path as created, moved or removed.
fn recheck(config: &FolderRootConfig, paths: &[PathBuf]) -> Option<Vec<PathCheck>> {
    recheck_paths(
        config,
        &FolderScanOptions::default(),
        &FolderScanCancellation::new(),
        None,
        &paths.iter().map(|path| (path.clone(), true)).collect(),
    )
}

#[test]
fn recheck_reports_disk_state_and_skips_excluded_ancestors() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir_all(root.join("Skip/deep")).unwrap();
    fs::write(root.join("Skip/deep/x.txt"), "x").unwrap();
    fs::write(root.join("here.txt"), "1234").unwrap();
    let config = config(root).with_exclude_rules(vec![FolderRule::name("Skip").unwrap()]);
    let checks = recheck(
        &config,
        &[
            root.to_path_buf(),
            root.join("Skip/deep/x.txt"),
            root.join("here.txt"),
            root.join("gone.txt"),
        ],
    )
    .unwrap();
    assert_eq!(checks.len(), 2);
    assert!(checks[1].path.ends_with("/here.txt"));
    let row = checks[1].document.as_ref().unwrap().result_row();
    assert_eq!(row.metadata().unwrap().size_bytes, 4);
    assert!(checks[0].document.is_none());
}

#[test]
fn doubtful_paths_and_roots_need_a_scan() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("a.txt"), "a").unwrap();
    let plain = config(root);
    assert!(recheck(&plain, &[root.join("LONGFI~1.TXT")]).is_none());
    assert!(recheck(&plain, &[root.join("draft~.txt")]).is_some());
    // Inside a folder, that folder is listed instead.
    fs::create_dir(root.join("in")).unwrap();
    fs::write(root.join("in/LongFileName.txt"), "a").unwrap();
    let checks = recheck(&plain, &[root.join("in/LONGFI~1.TXT")]).unwrap();
    assert!(checks[0].path.ends_with("/in") && checks[0].contents);
    assert!(checks[1].path.ends_with("/in/LongFileName.txt"));
    assert_eq!(checks.len(), 2);
    assert!(recheck(&plain, &[PathBuf::from("Z:/elsewhere/a.txt")]).is_none());
    let included = config(root).with_include_rules(vec![FolderRule::suffix(".txt").unwrap()]);
    assert!(recheck(&included, &[root.join("a.txt")]).is_none());
    let missing = config(&root.join("missing"));
    assert!(recheck(&missing, &[root.join("missing/a.txt")]).is_none());
}

#[cfg(windows)]
#[test]
fn paths_without_permission_are_skipped() {
    let dir = tempfile::tempdir().unwrap();
    let locked = dir.path().join("locked");
    fs::create_dir(&locked).unwrap();
    fs::write(locked.join("a.db"), "a").unwrap();
    fs::write(dir.path().join("b.txt"), "b").unwrap();
    let everyone = |change: &[&str]| {
        let mut command = std::process::Command::new("icacls");
        assert!(
            command
                .arg(&locked)
                .args(change)
                .output()
                .unwrap()
                .status
                .success()
        );
    };
    everyone(&["/deny", "*S-1-1-0:(OI)(CI)(RX)"]);
    let denied = fs::symlink_metadata(locked.join("a.db")).is_err();
    let checks = recheck(
        &config(dir.path()),
        &[locked.join("a.db"), dir.path().join("b.txt")],
    );
    everyone(&["/remove:d", "*S-1-1-0"]);
    assert!(denied, "the fixture must not be readable");
    let checks = checks.unwrap();
    assert_eq!(checks.len(), 1);
    assert!(checks[0].path.ends_with("/b.txt"));
}

#[test]
fn cache_contents_are_never_rechecked() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    fs::create_dir(&cache).unwrap();
    fs::write(cache.join("r.ffidx"), "x").unwrap();
    let checks = recheck_paths(
        &config(dir.path()),
        &FolderScanOptions::default(),
        &FolderScanCancellation::new(),
        Some(&cache),
        &ChangedPaths::from([(cache.join("r.ffidx"), true)]),
    );
    assert!(checks.unwrap().is_empty());
}

type Row = (String, String, u64);

/// Search order may differ from a fresh scan. File list order may not.
fn view(engine: &QueryEngine) -> (Vec<Row>, Vec<String>) {
    let page = PageRequest::new(0, 10_000);
    let token = CancellationToken::new();
    let mut found = Vec::new();
    for query in ["ext:txt", "file1", "path:sub/", "type:folder", "-file2"] {
        let result = evaluate_query(engine, &parse_query(query).unwrap(), page, &token).unwrap();
        found.extend(result.rows().iter().map(|row| {
            (
                query.to_owned(),
                row.path().to_owned(),
                row.metadata().unwrap().size_bytes,
            )
        }));
    }
    found.sort();
    let files = engine.browse_files(page, &token).unwrap();
    (
        found,
        files.iter().map(|row| row.path().to_owned()).collect(),
    )
}

#[test]
fn random_file_and_folder_edits_match_a_fresh_scan() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("sub")).unwrap();
    let config = config(root);
    let options = FolderScanOptions::default();
    let scan = |generation| {
        let report = scan_folder_root(&config, &options, &FolderScanCancellation::new()).unwrap();
        let documents = report.documents.documents().collect();
        QueryEngine::build(SnapshotGeneration::new(generation), documents)
    };
    for i in 0..40 {
        fs::write(root.join(format!("file{i}.txt")), "x").unwrap();
    }
    // The second index only learns about edits from the change journal, and
    // only after every third round.
    let mut position = ffinder_winfs_usn::journal_position(root);
    assert!(position.is_some() || !cfg!(windows), "no change journal");
    let mut engine = scan(1);
    let mut from_journal = engine.clone();
    let mut seed = 0x2545_F491_4F6C_DD1D_u64;
    let mut random = move |bound: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % bound
    };
    let path = |random: &mut dyn FnMut(u64) -> u64| {
        let folder = if random(2) == 0 { "" } else { "sub/" };
        root.join(format!("{folder}file{}.txt", random(60)))
    };
    let folder = |random: &mut dyn FnMut(u64) -> u64| {
        let parent = ["", "sub/", "dir0/", "dir1/", "dir1/dir2/"][random(5) as usize];
        root.join(format!("{parent}dir{}", random(4)))
    };
    for round in 0..300 {
        let mut changed = vec![root.join("sub")];
        for _ in 0..random(3) {
            let target = folder(&mut random);
            match random(4) {
                0 => {
                    let _ = fs::create_dir(&target);
                    let _ = fs::write(target.join("file1.txt"), "new");
                }
                1 => drop(fs::remove_dir_all(&target)),
                2 => drop(fs::write(&target, "file")),
                _ => {
                    let source = folder(&mut random);
                    let _ = fs::rename(&source, &target);
                    changed.push(source);
                }
            }
            changed.push(target);
        }
        for _ in 0..=random(4) {
            let target = path(&mut random);
            match random(3) {
                0 => fs::write(&target, "y".repeat(random(50) as usize)).unwrap(),
                1 => drop(fs::remove_file(&target)),
                _ => {
                    let source = path(&mut random);
                    let _ = fs::rename(&source, &target);
                    changed.push(source);
                }
            }
            changed.push(target);
        }
        let checks = recheck(&config, &changed).unwrap();
        let generation = SnapshotGeneration::new(round + 2);
        match engine.patch_folder(generation, "r", checks, options.max_entries) {
            FolderPatch::Updated(next) => engine = next,
            FolderPatch::Unchanged => {}
            FolderPatch::NeedsScan => panic!("edits must not need a scan, round {round}"),
        }
        assert_eq!(view(&engine), view(&scan(1)), "round {round}");
        if round % 3 == 2
            && let Some(since) = position
        {
            let changes = ffinder_winfs_usn::changes_since(root, since).unwrap();
            position = Some(changes.position);
            let stop = FolderScanCancellation::new();
            let (parents, moved) = (&changes.parents, &changes.moved);
            let checks = recheck_folders(&config, &options, &stop, None, parents, moved).unwrap();
            match from_journal.patch_folder(generation, "r", checks, options.max_entries) {
                FolderPatch::Updated(next) => from_journal = next,
                FolderPatch::Unchanged => {}
                FolderPatch::NeedsScan => panic!("journal needs a scan, round {round}"),
            }
            assert_eq!(view(&from_journal), view(&engine), "journal, round {round}");
        }
        let mut ids: Vec<ItemId> = engine.documents().map(|doc| doc.item_id()).collect();
        let total = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), total, "row IDs stay unique, round {round}");
    }
}
