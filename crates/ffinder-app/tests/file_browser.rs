//! Real host verification with reverse root order and excluded files.
#![cfg(windows)]
mod common;
use common::{Host, executable};
use ffinder_ipc::{
    FILE_PAGE_SIZE, IpcRequest, IpcResponse, NamedPipeName, PageSpec, SearchRequest,
};
use ffinder_query_engine::{SortField, SortOrder};
use std::fs;
use std::time::{Duration, Instant};

fn page(host: &Host, offset: usize) -> IpcResponse {
    host.request(IpcRequest::Search(SearchRequest {
        query: String::new(),
        page: PageSpec {
            offset,
            limit: FILE_PAGE_SIZE,
        },
        cancellation_id: None,
        sort: None,
        preferred: Vec::new(),
    }))
}

/// What the disk space page, the duplicate search and the search box send.
fn sorted(host: &Host, query: &str, field: SortField, preferred: &[&str]) -> IpcResponse {
    host.request(IpcRequest::Search(SearchRequest {
        query: query.into(),
        page: PageSpec {
            offset: 0,
            limit: 1000,
        },
        cancellation_id: None,
        sort: Some(SortOrder {
            field,
            descending: field == SortField::Size,
        }),
        preferred: preferred.iter().map(|path| (*path).to_owned()).collect(),
    }))
}

fn check_requests_of_the_window(host: &Host, folder: &str, files: usize, favorite: &str) {
    let query = format!("in:\"{folder}\"");
    let IpcResponse::Search { rows, .. } = sorted(host, &query, SortField::Size, &[]) else {
        panic!("expected the contents of a folder")
    };
    let [nested] = &rows[..] else {
        panic!("expected one folder, got {}", rows.len())
    };
    assert_eq!(nested.path(), format!("{folder}/nested"));
    assert_eq!(nested.metadata().unwrap().size_bytes, 124 * 6);

    let IpcResponse::FilePage { rows, total, .. } = sorted(host, "", SortField::Size, &[]) else {
        panic!("expected the largest files")
    };
    assert_eq!(total, files);
    assert!(!rows.is_empty());

    let IpcResponse::Search {
        rows, corrected, ..
    } = sorted(host, "reprot", SortField::Relevance, &[favorite])
    else {
        panic!("expected corrected results")
    };
    assert_eq!(corrected.as_deref(), Some("report"));
    assert_eq!(rows[0].path(), favorite);
}

fn wait_for_list(host: &Host, expected: &[String]) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let mut actual = vec![];
        let mut first = None;
        loop {
            let IpcResponse::FilePage {
                generation,
                rows,
                total,
                preview,
                ..
            } = page(host, actual.len())
            else {
                panic!("expected browse response")
            };
            assert!(rows.len() <= 100);
            if preview || total != expected.len() || first.is_some_and(|g| g != generation) {
                break;
            }
            first = Some(generation);
            assert!(!rows.is_empty());
            actual.extend(rows.iter().map(|row| row.path().to_owned()));
            if actual.len() >= total {
                break;
            }
        }
        if actual == expected {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "file listing did not converge: {} / {}",
            actual.len(),
            expected.len()
        );
        std::thread::sleep(Duration::from_millis(80));
    }
}

#[test]
fn empty_search_browses_live_files_in_path_order_across_pages_and_restart() {
    let profile = tempfile::tempdir().unwrap();
    let base = profile.path();
    let pipe = NamedPipeName::new(format!("ffinder-browse-{}", std::process::id())).unwrap();
    assert!(
        executable(base)
            .args(["admin", "cache", "enable"])
            .output()
            .unwrap()
            .status
            .success()
    );
    let host = Host::start(base, &pipe);
    let mut paths = Vec::new();
    let mut expected = Vec::new();
    for root in ["Zulu", "alpha"] {
        let dir = base.join(root);
        fs::create_dir_all(dir.join("nested")).unwrap();
        fs::write(dir.join("skip.tmp"), b"excluded").unwrap();
        for index in (0..124).rev() {
            let file = dir.join(format!("nested/report-{index:03}.txt"));
            fs::write(&file, b"report").unwrap();
            expected.push(file.to_str().unwrap().replace('\\', "/"));
        }
        paths.push(dir.to_str().unwrap().to_owned());
    }
    assert!(matches!(
        host.request(IpcRequest::FolderSetup {
            paths,
            exclusions: vec!["*.tmp".into()]
        }),
        IpcResponse::FolderRoots { .. }
    ));
    expected.sort_by_key(|s| s.to_lowercase());
    wait_for_list(&host, &expected);
    assert!(matches!(page(&host,248),IpcResponse::FilePage{rows,total:248,..} if rows.is_empty()));
    let zulu = base.join("Zulu").to_str().unwrap().replace('\\', "/");
    check_requests_of_the_window(&host, &zulu, 248, &expected[200]);
    let inserted = base.join("alpha/000-new.txt");
    fs::write(&inserted, b"new").unwrap();
    expected.insert(0, inserted.to_str().unwrap().replace('\\', "/"));
    wait_for_list(&host, &expected);
    fs::remove_file(expected.remove(102)).unwrap();
    wait_for_list(&host, &expected);
    host.shutdown();
    let restarted = Host::start(base, &pipe);
    wait_for_list(&restarted, &expected);
    restarted.shutdown();
}
