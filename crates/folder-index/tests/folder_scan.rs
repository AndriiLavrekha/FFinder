use std::fs;
use std::path::{Path, PathBuf};

use ffinder_core_model::ItemId;
use ffinder_folder_index::{
    FolderRootConfig, FolderRootId, FolderRootState, FolderRule, FolderScanCancellation,
    FolderScanOptions, scan_folder_root,
};
use ffinder_query_engine::SearchResultSource;

#[test]
fn recursive_scan_indexes_files_and_directories_with_folder_source() {
    let fixture = TestDir::new("recursive_scan_indexes_files");
    fixture.write_file("docs/report.txt", "alpha");
    fixture.write_file("docs/skip.tmp", "skip");
    fixture.write_file("target/build.log", "skip");

    let config = FolderRootConfig::new(
        FolderRootId::new("folder-root-1").unwrap(),
        fixture.path().to_path_buf(),
    )
    .with_include_rules(vec![FolderRule::suffix(".txt").unwrap()])
    .with_exclude_rules(vec![FolderRule::prefix("target/").unwrap()]);

    let report = scan_folder_root(
        &config,
        &FolderScanOptions::default(),
        &FolderScanCancellation::new(),
    )
    .expect("scan succeeds");

    assert_eq!(report.state, FolderRootState::Stale);
    assert!(!report.limit_reached);
    assert!(report.offline_reason.is_none());
    assert_eq!(report.documents.len(), 1);
    let document = report.documents.documents().next().unwrap();
    assert_eq!(document.item_id(), ItemId::new(1));
    assert_eq!(
        document.path(),
        fixture
            .path()
            .join("docs/report.txt")
            .to_string_lossy()
            .replace('\\', "/")
    );
    assert_eq!(
        document.source(),
        &SearchResultSource::folder_root("folder-root-1")
    );
}

#[test]
fn offline_root_reports_state_without_error_or_documents() {
    let fixture = TestDir::new("offline_root_reports_state");
    let missing = fixture.path().join("missing");
    let config = FolderRootConfig::new(FolderRootId::new("missing-root").unwrap(), missing);

    let report = scan_folder_root(
        &config,
        &FolderScanOptions::default(),
        &FolderScanCancellation::new(),
    )
    .expect("offline is a report state");

    assert_eq!(report.state, FolderRootState::Offline);
    assert!(report.documents.is_empty());
    assert_eq!(
        report.offline_reason.as_deref(),
        Some("folder root is not available")
    );
}

#[test]
fn scanner_respects_entry_limit_and_reports_stale_limit_reached() {
    let fixture = TestDir::new("scanner_respects_entry_limit");
    fixture.write_file("a.txt", "a");
    fixture.write_file("b.txt", "b");

    let config = FolderRootConfig::new(
        FolderRootId::new("limited-root").unwrap(),
        fixture.path().to_path_buf(),
    );
    let options = FolderScanOptions {
        max_entries: 1,
        max_depth: 8,
    };

    let report =
        scan_folder_root(&config, &options, &FolderScanCancellation::new()).expect("scan succeeds");

    assert_eq!(report.documents.len(), 1);
    assert!(report.limit_reached);
    assert_eq!(report.state, FolderRootState::Stale);
}

#[test]
fn scanner_stops_before_io_when_cancelled() {
    let fixture = TestDir::new("scanner_stops_before_io");
    fixture.write_file("a.txt", "a");
    let config = FolderRootConfig::new(
        FolderRootId::new("cancelled-root").unwrap(),
        fixture.path().to_path_buf(),
    );
    let cancellation = FolderScanCancellation::new();
    cancellation.cancel();

    let error = scan_folder_root(&config, &FolderScanOptions::default(), &cancellation)
        .expect_err("cancelled scan fails");

    assert_eq!(error.to_string(), "folder scan cancelled");
}

#[test]
fn rejects_ambiguous_folder_rule_syntax() {
    assert!(FolderRule::prefix("../outside").is_err());
    assert!(FolderRule::suffix("").is_err());
    assert!(FolderRootId::new("").is_err());
    assert!(FolderRootId::new("has space").is_err());
}

struct TestDir {
    path: PathBuf,
}

impl TestDir {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "ffinder-folder-index-{name}-{}",
            std::process::id()
        ));
        if path.exists() {
            fs::remove_dir_all(&path).expect("old test dir removed");
        }
        fs::create_dir_all(&path).expect("test dir created");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }

    fn write_file(&self, relative: &str, contents: &str) {
        let path = self.path.join(relative);
        fs::create_dir_all(path.parent().expect("file has parent")).expect("parent created");
        fs::write(path, contents).expect("file written");
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[test]
fn scan_uses_real_local_dates_and_reports_depth_truncation_without_skipping_siblings() {
    use ffinder_query_engine::{
        CancellationToken, PageRequest, QueryEngine, evaluate_query, parse_query,
    };
    let fixture = TestDir::new("dated_files");
    fixture.write_file("deep/skipped.txt", "x");
    let midnight = chrono::NaiveDate::from_ymd_opt(2024, 2, 29)
        .and_then(|day| day.and_hms_opt(0, 0, 0))
        .and_then(|time| time.and_local_timezone(chrono::Local).earliest())
        .unwrap()
        .timestamp() as u64;
    for (name, seconds) in [("before.txt", midnight - 1), ("leap.txt", midnight)] {
        fixture.write_file(name, "data");
        let file = fs::OpenOptions::new()
            .write(true)
            .open(fixture.path().join(name))
            .unwrap();
        file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(seconds))
            .unwrap();
    }
    let config = FolderRootConfig::new(
        FolderRootId::new("dated").unwrap(),
        fixture.path().to_owned(),
    );
    let report = scan_folder_root(
        &config,
        &FolderScanOptions {
            max_depth: 0,
            max_entries: 10,
        },
        &FolderScanCancellation::new(),
    )
    .unwrap();
    let engine = QueryEngine::build(
        ffinder_core_model::SnapshotGeneration::new(1),
        report.documents.documents().collect(),
    );
    for (date, expected) in [("2024-02-28", "before.txt"), ("2024-02-29", "leap.txt")] {
        let query = parse_query(&format!("type:file modified:{date}..{date}")).unwrap();
        let page = evaluate_query(
            &engine,
            &query,
            PageRequest::new(0, 10),
            &CancellationToken::new(),
        )
        .unwrap();
        assert_eq!(page.rows().len(), 1);
        assert!(page.rows()[0].path().ends_with(expected));
        let times = page.rows()[0].metadata().unwrap().times;
        let last_second = u64::from(expected == "before.txt");
        assert_eq!(u64::from(times.modified), midnight - last_second);
        if cfg!(windows) {
            assert!(u64::from(times.created) > midnight);
        }
    }
    assert!(report.limit_reached);
}

#[test]
fn default_folder_budget_accepts_twenty_million_entries_with_a_depth_bound() {
    let options = FolderScanOptions::default();
    assert_eq!(options.max_entries, 20_000_000);
    assert_eq!(options.max_depth, 64);
}

#[test]
fn exhausted_index_budget_marks_coverage_partial_before_publishing_more_rows() {
    let fixture = TestDir::new("memory-budget");
    fixture.write_file("file.txt", "test");
    let config = FolderRootConfig::new(
        FolderRootId::new("test").unwrap(),
        fixture.path().to_owned(),
    );
    let report = ffinder_folder_index::scan_folder_root_with_budget(
        &config,
        &FolderScanOptions::default(),
        &FolderScanCancellation::new(),
        32,
        None,
    )
    .unwrap();
    assert!(report.limit_reached);
    assert!(report.documents.is_empty());
}

#[test]
fn scans_do_not_collect_cache_files_when_their_parent_is_indexed() {
    let fixture = TestDir::new("managed-cache");
    fixture.write_file("folder.cache/private.ffidx", "internal");
    fixture.write_file("visible.txt", "document");
    let config = FolderRootConfig::new(
        FolderRootId::new("test").unwrap(),
        fixture.path().to_owned(),
    );
    let report = ffinder_folder_index::scan_folder_root_with_budget(
        &config,
        &FolderScanOptions::default(),
        &FolderScanCancellation::new(),
        1_000_000,
        Some(&fixture.path().join("folder.cache")),
    )
    .unwrap();
    assert!(
        report
            .documents
            .documents()
            .any(|d| d.path().ends_with("visible.txt"))
    );
    assert!(
        !report
            .documents
            .documents()
            .any(|d| d.path().ends_with("private.ffidx"))
    );
}
