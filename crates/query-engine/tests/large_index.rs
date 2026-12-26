//! An opt-in in-memory test. The filesystem baseline lives in the service host.
use ffinder_core_model::{ItemId, ItemKind, SnapshotGeneration};
use ffinder_query_engine::{
    CancellationToken, FolderPatch, PageRequest, PathCheck, QueryEngine, SearchDocument,
    SearchResultSource, SortField, SortOrder, evaluate_query, evaluate_search, parse_query,
};
use std::time::Instant;

#[test]
#[ignore = "builds up to two million synthetic documents in release mode"]
fn large_folder_index() {
    let count = std::env::var("FFINDER_BENCH_ENTRIES")
        .unwrap_or_else(|_| "1000000".into())
        .parse::<usize>()
        .unwrap();
    assert!([500_000, 1_000_000, 2_000_000].contains(&count));
    let start = Instant::now();
    let source = std::sync::Arc::new(SearchResultSource::folder_root("archive"));
    let documents: Vec<_> = (0..count)
        .map(|i| {
            let name = format!("report-{i:06}.txt");
            SearchDocument::new_with_source(
                ItemId::new(i as u64 + 1),
                format!("C:/work/archive/{:04}/{name}", i / 1000),
                name,
                ItemKind::File,
                42,
                20261222,
                source.clone(),
            )
        })
        .collect();
    let engine = QueryEngine::build(SnapshotGeneration::new(1), documents);
    println!(
        "retained_estimate_bytes={}",
        ffinder_query_engine::INDEX_BYTES_BUDGET - engine.available_budget("other")
    );
    assert!(engine.within_budget());
    println!(
        "entries={count} build_ms={} pid={}",
        start.elapsed().as_millis(),
        std::process::id()
    );
    assert_eq!(engine.file_count(), count);
    for offset in [0, count / 2, count - 100] {
        let start = Instant::now();
        let rows = engine
            .browse_files(PageRequest::new(offset, 100), &CancellationToken::new())
            .unwrap();
        println!(
            "browse_offset={offset} page_us={}",
            start.elapsed().as_micros()
        );
        assert_eq!(rows.len(), 100);
        assert!(rows.windows(2).all(|pair| pair[0].path() < pair[1].path()));
        assert_eq!(rows[0].item_id(), ItemId::new(offset as u64 + 1));
    }
    let start = Instant::now();
    let query = parse_query("within:\"C:/work\" size:>=40").unwrap();
    let largest = PageRequest::new(0, 1000).sorted(Some(SortOrder {
        field: SortField::Size,
        descending: true,
    }));
    let page = evaluate_query(&engine, &query, largest, &CancellationToken::new()).unwrap();
    println!("search map_page_ms={}", start.elapsed().as_millis());
    assert_eq!(page.rows().len(), 1000);
    let best = PageRequest::new(0, 50).sorted(Some(SortOrder {
        field: SortField::Relevance,
        descending: false,
    }));
    for (query, corrected) in [("report", None), ("reprot", Some("report"))] {
        let start = Instant::now();
        let query = parse_query(query).unwrap();
        let token = CancellationToken::new();
        let found = evaluate_search(&engine, &query, best, &[], &token).unwrap();
        println!(
            "search corrected={corrected:?} ms={}",
            start.elapsed().as_millis()
        );
        assert_eq!(found.0.rows().len(), 50);
        assert_eq!(found.1.as_deref(), corrected);
    }
    for field in [
        SortField::Name,
        SortField::Size,
        SortField::Modified,
        SortField::Kind,
    ] {
        let page = PageRequest::new(count / 2, 100).sorted(Some(SortOrder {
            field,
            descending: true,
        }));
        let token = CancellationToken::new();
        let mut times = [0; 3];
        for time in &mut times[..2] {
            let start = Instant::now();
            assert_eq!(engine.browse_files(page, &token).unwrap().len(), 100);
            *time = start.elapsed().as_micros();
        }
        let start = Instant::now();
        let all = evaluate_query(&engine, &parse_query("report").unwrap(), page, &token);
        assert_eq!(all.unwrap().rows().len(), 100);
        times[2] = start.elapsed().as_micros();
        println!(
            "sort={field:?} first_us={} cached_us={} search_us={}",
            times[0], times[1], times[2]
        );
    }
    let mut samples = Vec::new();
    for i in 0..50 {
        let number = count - 1 - i * 7919;
        let query = parse_query(&format!("report-{number:06} ext:txt")).unwrap();
        let now = Instant::now();
        let page = evaluate_query(
            &engine,
            &query,
            PageRequest::new(0, 50),
            &CancellationToken::new(),
        )
        .unwrap();
        samples.push(now.elapsed().as_micros());
        assert_eq!(page.item_ids(), [ItemId::new(number as u64 + 1)]);
    }
    samples.sort_unstable();
    println!("selective_p95_us={}", samples[47]);
    let now = Instant::now();
    let last = evaluate_query(
        &engine,
        &parse_query("ext:txt").unwrap(),
        PageRequest::new(count - 1, 50),
        &CancellationToken::new(),
    )
    .unwrap();
    assert_eq!(last.item_ids(), [ItemId::new(count as u64)]);
    assert_eq!(last.next_offset(), None);
    println!("deep_page_ms={}", now.elapsed().as_millis());
    // The longest extension list, compared with every name.
    let now = Instant::now();
    let none = evaluate_query(
        &engine,
        &parse_query("type:code").unwrap(),
        PageRequest::new(0, 50),
        &CancellationToken::new(),
    )
    .unwrap();
    assert!(none.rows().is_empty());
    println!("category_ms={}", now.elapsed().as_millis());
    // Every row matches, and every name differs.
    for text in ["r", "report 1", "type:file"] {
        let best = SortOrder {
            field: SortField::Relevance,
            descending: false,
        };
        let now = Instant::now();
        let found = evaluate_query(
            &engine,
            &parse_query(text).unwrap(),
            PageRequest::new(0, 50).sorted(Some(best)),
            &CancellationToken::new(),
        )
        .unwrap();
        assert_eq!(found.rows().len(), 50);
        println!("best_match={text:?} ms={}", now.elapsed().as_millis());
    }
    // Narrow to a row well beyond the first page. Reverse order gives each
    // fresh request a longer predecessor, so it cannot reuse a prefix.
    let words = [
        "report-23",
        "report-234",
        "report-2345",
        "report-23456",
        "report-234567",
    ];
    let mut fresh = Vec::new();
    let mut narrowed = Vec::new();
    let token = CancellationToken::new();
    let timed = |word| {
        let query = parse_query(word).unwrap();
        let start = Instant::now();
        let result = evaluate_search(&engine, &query, best, &[], &token).unwrap();
        (start.elapsed().as_micros(), result)
    };
    for _ in 0..7 {
        let reference: Vec<_> = words.into_iter().rev().map(timed).collect();
        let typing = words.map(timed);
        assert_eq!(
            typing.last().unwrap().1.0.item_ids(),
            [ItemId::new(234_568)]
        );
        for (reference, actual) in reference.iter().rev().zip(&typing) {
            assert_eq!(reference.1, actual.1);
        }
        fresh.push(reference.iter().map(|sample| sample.0).sum::<u128>());
        narrowed.push(typing.iter().map(|sample| sample.0).sum::<u128>());
    }
    fresh.sort_unstable();
    narrowed.sort_unstable();
    println!(
        "typing_5_median_us={} fresh_5_median_us={}",
        narrowed[3], fresh[3]
    );
    let now = Instant::now();
    let deep = evaluate_search(
        &engine,
        &parse_query("report").unwrap(),
        PageRequest::new(count - 50, 50).sorted(Some(SortOrder {
            field: SortField::Relevance,
            descending: false,
        })),
        &[],
        &token,
    )
    .unwrap();
    assert_eq!(deep.0.rows().len(), 50);
    assert_eq!(deep.0.next_offset(), None);
    println!("deep_relevance_ms={}", now.elapsed().as_millis());
    let snapshot = engine
        .encode_folder("archive", "archive", &Default::default())
        .unwrap();
    drop(engine);
    let start = Instant::now();
    let restored = QueryEngine::build(SnapshotGeneration::new(1), vec![])
        .restore_folder(
            SnapshotGeneration::new(2),
            "archive",
            std::path::Path::new("C:/work/archive"),
            "archive",
            &snapshot,
            count,
        )
        .unwrap()
        .0;
    println!(
        "snapshot_bytes={} restore_ms={}",
        snapshot.len(),
        start.elapsed().as_millis()
    );
    let query = parse_query(&format!("report-{:06} ext:txt", count - 1)).unwrap();
    let page = evaluate_query(
        &restored,
        &query,
        PageRequest::new(0, 1),
        &CancellationToken::new(),
    )
    .unwrap();
    assert_eq!(page.item_ids(), [ItemId::new(count as u64)]);
}

/// Edits files the way a busy drive does, a few at a time.
#[test]
#[ignore = "patches a synthetic index of two million documents in release mode"]
fn small_edits_in_a_large_index() {
    let source = std::sync::Arc::new(SearchResultSource::folder_root("archive"));
    let document = |i: usize, size| {
        let name = format!("report-{i:07}.txt");
        let path = format!("C:/work/archive/{:06}/{name}", i / 10);
        let id = ItemId::new(i as u64 + 1);
        SearchDocument::new_with_source(id, path, name, ItemKind::File, size, 1, source.clone())
    };
    let count = 2_000_000;
    let documents = (0..count).map(|i| document(i, 1)).collect();
    let mut engine = QueryEngine::build(SnapshotGeneration::new(1), documents);
    let mut edited = 0;
    for batch in [5, 5, 5, 1_000, 5, 10_000, 5, 15_000, 5, 5] {
        let checks = (edited..edited + batch).map(|i| {
            let document = document(i * 61, 2);
            PathCheck {
                path: document.path().to_owned(),
                document: Some(document),
                contents: false,
                children: false,
            }
        });
        let checks = checks.collect();
        edited += batch;
        let now = Instant::now();
        let generation = SnapshotGeneration::new(edited as u64 + 1);
        let FolderPatch::Updated(next) =
            engine.patch_folder(generation, "archive", checks, 2 * count)
        else {
            panic!("the edits must fit");
        };
        println!(
            "edited={batch} before={} patch_ms={}",
            edited - batch,
            now.elapsed().as_millis()
        );
        engine = next;
    }
    assert_eq!(engine.file_count(), count);
}

#[test]
#[ignore = "two roots with long paths, restore and replace 500,000 synthetic rows"]
fn long_path_restart() {
    let rows = |id: &str, version: &str| {
        let source = std::sync::Arc::new(SearchResultSource::folder_root(id));
        let base = format!("C:/{id}/{}", "long-subdirectory/".repeat(7));
        (0..250_000)
            .map(|i| {
                let name = format!("{version}-{i:06}.txt");
                SearchDocument::new_with_source(
                    ItemId::new(i + 1),
                    format!("{base}{name}"),
                    name,
                    ItemKind::File,
                    42,
                    20261222,
                    source.clone(),
                )
            })
            .collect::<Vec<_>>()
    };
    let mut blobs = Vec::new();
    for id in ["first", "second"] {
        let engine = QueryEngine::build(SnapshotGeneration::new(1), rows(id, "before"));
        blobs.push((
            id,
            engine.encode_folder(id, id, &Default::default()).unwrap(),
        ));
    }
    let bytes: usize = blobs.iter().map(|(_, data)| data.len()).sum();
    let mut engine = QueryEngine::build(SnapshotGeneration::new(1), vec![]);
    let start = Instant::now();
    for (id, blob) in blobs {
        engine = engine
            .restore_folder(
                SnapshotGeneration::new(engine.generation().get() + 1),
                id,
                std::path::Path::new(&format!("C:/{id}")),
                id,
                &blob,
                1_000_000,
            )
            .unwrap()
            .0;
    }
    println!(
        "snapshot_bytes={bytes} restore_ms={}",
        start.elapsed().as_millis()
    );
    let start = Instant::now();
    let updated = engine.rebuild_folder(
        SnapshotGeneration::new(4),
        "second",
        rows("second", "after"),
    );
    assert!(updated.within_budget());
    println!("replace_ms={}", start.elapsed().as_millis());
    let matches = |index: &QueryEngine, term: &str| {
        evaluate_query(
            index,
            &parse_query(term).unwrap(),
            PageRequest::new(0, 10),
            &CancellationToken::new(),
        )
        .unwrap()
        .rows()
        .len()
    };
    assert_eq!(matches(&engine, "before-249999"), 2);
    assert_eq!(matches(&updated, "before-249999"), 1);
    assert_eq!(matches(&updated, "after-249999"), 1);
}
