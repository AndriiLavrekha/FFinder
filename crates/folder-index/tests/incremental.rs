use std::fs;
use std::path::{Path, PathBuf};

use ffinder_core_model::{ItemId, SnapshotGeneration};
use ffinder_folder_index::{
    FolderRootConfig, FolderRootId, FolderRule, FolderScanCancellation, FolderScanOptions,
    recheck_paths, scan_folder_root,
};
use ffinder_query_engine::{
    CancellationToken, FolderPatch, PageRequest, PathCheck, QueryEngine, evaluate_query,
    parse_query,
};

fn config(root: &Path) -> FolderRootConfig {
    FolderRootConfig::new(FolderRootId::new("r").unwrap(), root.to_path_buf())
}

fn recheck(config: &FolderRootConfig, paths: &[PathBuf]) -> Option<Vec<PathCheck>> {
    recheck_paths(
        config,
        &FolderScanOptions::default(),
        &FolderScanCancellation::new(),
        None,
        paths,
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
    assert!(checks[0].path.ends_with("/here.txt"));
    let row = checks[0].document.as_ref().unwrap().result_row();
    assert_eq!(row.metadata().unwrap().size_bytes, 4);
    assert!(checks[1].document.is_none());
}

#[test]
fn doubtful_paths_and_roots_need_a_scan() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("a.txt"), "a").unwrap();
    let plain = config(root);
    assert!(recheck(&plain, &[root.join("LONGFI~1.TXT")]).is_none());
    assert!(recheck(&plain, &[root.join("draft~.txt")]).is_some());
    assert!(recheck(&plain, &[PathBuf::from("Z:/elsewhere/a.txt")]).is_none());
    let included = config(root).with_include_rules(vec![FolderRule::suffix(".txt").unwrap()]);
    assert!(recheck(&included, &[root.join("a.txt")]).is_none());
    let missing = config(&root.join("missing"));
    assert!(recheck(&missing, &[root.join("missing/a.txt")]).is_none());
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
        &[cache.join("r.ffidx")],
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
fn random_file_edits_match_a_fresh_scan() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("sub")).unwrap();
    let config = config(root);
    let options = FolderScanOptions::default();
    let scan = |generation| {
        let report = scan_folder_root(&config, &options, &FolderScanCancellation::new()).unwrap();
        QueryEngine::build(SnapshotGeneration::new(generation), report.documents)
    };
    for i in 0..40 {
        fs::write(root.join(format!("file{i}.txt")), "x").unwrap();
    }
    let mut engine = scan(1);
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
    for round in 0..300 {
        let mut changed = vec![root.join("sub")];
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
            FolderPatch::NeedsScan => panic!("file edits must not need a scan, round {round}"),
        }
        assert_eq!(view(&engine), view(&scan(1)), "round {round}");
        let mut ids: Vec<ItemId> = engine.documents().map(|doc| doc.item_id()).collect();
        let total = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), total, "row IDs stay unique, round {round}");
    }
}
