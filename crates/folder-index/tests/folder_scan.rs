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
    assert_eq!(report.documents[0].item_id(), ItemId::new(1));
    assert!(report.documents[0].path().ends_with("docs/report.txt"));
    assert!(
        !report.documents[0].path().contains(":/\\"),
        "drive-letter paths must not keep the root separator, got {}",
        report.documents[0].path()
    );
    assert_eq!(
        report.documents[0].source(),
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
