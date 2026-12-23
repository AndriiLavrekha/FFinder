use ffinder_core_model::{ItemId, ItemKind, SnapshotGeneration};
use ffinder_query_engine::{
    CancellationToken, PageRequest, QueryEngine, SearchDocument, SearchResultPage, SearchResultRow,
    SearchResultSource, benchmark_synthetic_corpus, evaluate_query, parse_query,
    v1_query_benchmark_reports, v1_regex_benchmark_reports,
};

#[test]
fn evaluator_matches_literals_fields_negation_and_paging() {
    let engine = QueryEngine::build(
        SnapshotGeneration::new(7),
        vec![
            SearchDocument::new(
                ItemId::new(1),
                "C:/src/main.rs",
                "main.rs",
                ItemKind::File,
                120,
                20260701,
            ),
            SearchDocument::new(
                ItemId::new(2),
                "C:/src/draft.txt",
                "draft.txt",
                ItemKind::File,
                40,
                20260702,
            ),
            SearchDocument::new(
                ItemId::new(3),
                "C:/src/bin",
                "bin",
                ItemKind::Directory,
                0,
                20260703,
            ),
        ],
    );
    let query = parse_query("src -draft type:file size:>=100").expect("query parses");

    let page = evaluate_query(
        &engine,
        &query,
        PageRequest::new(0, 10),
        &CancellationToken::new(),
    )
    .expect("query evaluates");

    assert_eq!(
        page,
        SearchResultPage::new(
            SnapshotGeneration::new(7),
            vec![
                SearchResultRow::new(ItemId::new(1), "C:/src/main.rs").with_metadata(
                    ItemKind::File,
                    120,
                    20260701
                )
            ],
            None
        )
    );
}

#[test]
fn evaluator_respects_cancellation_before_evaluation() {
    let engine = QueryEngine::build(
        SnapshotGeneration::new(1),
        vec![SearchDocument::new(
            ItemId::new(1),
            "C:/file.txt",
            "file.txt",
            ItemKind::File,
            1,
            20260701,
        )],
    );
    let query = parse_query("file").expect("query parses");
    let token = CancellationToken::new();
    token.cancel();

    let err = evaluate_query(&engine, &query, PageRequest::new(0, 10), &token).unwrap_err();

    assert_eq!(err, ffinder_query_engine::QueryEvaluationError::Cancelled);
}

#[test]
fn evaluator_filters_path_type_modified_and_returns_stable_pages() {
    let engine = QueryEngine::build(
        SnapshotGeneration::new(9),
        vec![
            SearchDocument::new(
                ItemId::new(1),
                "C:/src/archive/report.txt",
                "report.txt",
                ItemKind::File,
                10,
                20260701,
            ),
            SearchDocument::new(
                ItemId::new(2),
                "C:/src/archive/summary.txt",
                "summary.txt",
                ItemKind::File,
                20,
                20260702,
            ),
            SearchDocument::new(
                ItemId::new(3),
                "C:/src/archive/photos",
                "photos",
                ItemKind::Directory,
                0,
                20260703,
            ),
        ],
    );
    let query = parse_query("path:archive type:file modified:2026-07-01..2026-07-02")
        .expect("query parses");

    let first = evaluate_query(
        &engine,
        &query,
        PageRequest::new(0, 1),
        &CancellationToken::new(),
    )
    .expect("first page evaluates");
    let second = evaluate_query(
        &engine,
        &query,
        PageRequest::new(1, 1),
        &CancellationToken::new(),
    )
    .expect("second page evaluates");

    assert_eq!(
        first,
        SearchResultPage::new(
            SnapshotGeneration::new(9),
            vec![
                SearchResultRow::new(ItemId::new(1), "C:/src/archive/report.txt").with_metadata(
                    ItemKind::File,
                    10,
                    20260701
                )
            ],
            Some(1)
        )
    );
    assert_eq!(first.generation(), SnapshotGeneration::new(9));
    assert_eq!(first.item_ids(), vec![ItemId::new(1)]);
    assert_eq!(first.rows()[0].path(), "C:/src/archive/report.txt");
    assert_eq!(first.next_offset(), Some(1));
    assert_eq!(
        second,
        SearchResultPage::new(
            SnapshotGeneration::new(9),
            vec![
                SearchResultRow::new(ItemId::new(2), "C:/src/archive/summary.txt").with_metadata(
                    ItemKind::File,
                    20,
                    20260702
                )
            ],
            None
        )
    );
}

#[test]
fn evaluator_preserves_folder_root_source_in_result_rows() {
    let engine = QueryEngine::build(
        SnapshotGeneration::new(10),
        vec![SearchDocument::new_with_source(
            ItemId::new(1),
            "D:/shared/report.txt",
            "report.txt",
            ItemKind::File,
            10,
            20260701,
            SearchResultSource::folder_root("folder-root-1"),
        )],
    );
    let query = parse_query("report").expect("query parses");

    let page = evaluate_query(
        &engine,
        &query,
        PageRequest::new(0, 10),
        &CancellationToken::new(),
    )
    .expect("query evaluates");

    assert_eq!(
        page.rows(),
        &[SearchResultRow::new_with_source(
            ItemId::new(1),
            "D:/shared/report.txt",
            SearchResultSource::folder_root("folder-root-1"),
        )
        .with_metadata(ItemKind::File, 10, 20260701)]
    );
    assert_eq!(
        page.rows()[0].source(),
        &SearchResultSource::folder_root("folder-root-1")
    );
}

#[test]
fn evaluator_matches_bounded_regex_against_name_and_path_with_cancellation() {
    let engine = QueryEngine::build(
        SnapshotGeneration::new(11),
        vec![
            SearchDocument::new(
                ItemId::new(1),
                "C:/reports/report-2026.txt",
                "report-2026.txt",
                ItemKind::File,
                10,
                20260701,
            ),
            SearchDocument::new(
                ItemId::new(2),
                "C:/reports/report-draft.txt",
                "report-draft.txt",
                ItemKind::File,
                10,
                20260701,
            ),
            SearchDocument::new(
                ItemId::new(3),
                "C:/notes/todo.txt",
                "todo.txt",
                ItemKind::File,
                10,
                20260701,
            ),
        ],
    );
    let query = parse_query(r#"regex:"^report-[0-9]+\.txt$" type:file"#).expect("query parses");

    let page = evaluate_query(
        &engine,
        &query,
        PageRequest::new(0, 10),
        &CancellationToken::new(),
    )
    .expect("query evaluates");

    assert_eq!(
        page.rows(),
        &[
            SearchResultRow::new(ItemId::new(1), "C:/reports/report-2026.txt").with_metadata(
                ItemKind::File,
                10,
                20260701
            )
        ]
    );

    let token = CancellationToken::with_check_budget(1);
    let err = evaluate_query(&engine, &query, PageRequest::new(0, 10), &token).unwrap_err();
    assert_eq!(err, ffinder_query_engine::QueryEvaluationError::Cancelled);
}

#[test]
fn evaluator_observes_cancellation_during_candidate_filtering() {
    let engine = QueryEngine::build(
        SnapshotGeneration::new(3),
        ffinder_query_engine::synthetic_corpus("medium"),
    );
    let query = parse_query("file type:file").expect("query parses");
    let token = CancellationToken::with_check_budget(2);

    let err = evaluate_query(&engine, &query, PageRequest::new(0, 10), &token).unwrap_err();

    assert_eq!(err, ffinder_query_engine::QueryEvaluationError::Cancelled);
}

#[test]
fn v1_regex_benchmark_reports_enforce_deterministic_operation_budgets() {
    let reports = v1_regex_benchmark_reports();

    assert_eq!(reports.len(), 3);
    assert!(reports.iter().all(|report| report.within_budget()));

    let large = reports
        .iter()
        .find(|report| report.corpus == "large")
        .expect("large report should exist");
    assert_eq!(large.documents, 4096);
    assert_eq!(large.evaluated_documents, 4096);
    assert_eq!(large.max_evaluated_documents, 4096);
}

#[test]
fn synthetic_corpus_provides_stable_small_medium_and_large_sets() {
    assert_eq!(ffinder_query_engine::synthetic_corpus("small").len(), 16);
    assert_eq!(ffinder_query_engine::synthetic_corpus("medium").len(), 256);
    assert_eq!(ffinder_query_engine::synthetic_corpus("large").len(), 4096);
    assert_eq!(
        benchmark_synthetic_corpus("small")
            .expect("benchmark report")
            .documents,
        16
    );
}

#[test]
fn v1_query_benchmark_reports_enforce_deterministic_operation_budgets() {
    let reports = v1_query_benchmark_reports();

    assert_eq!(reports.len(), 3);
    assert!(reports.iter().all(|report| report.within_budget()));

    let large = reports
        .iter()
        .find(|report| report.corpus == "large")
        .expect("large report should exist");
    assert_eq!(large.documents, 4096);
    assert_eq!(large.matched_documents, 4096);
    assert_eq!(large.evaluated_documents, 4096);
    assert_eq!(large.max_evaluated_documents, 4096);
}

#[test]
fn absent_trigram_avoids_visiting_the_whole_corpus() {
    let engine = QueryEngine::build(
        SnapshotGeneration::new(1),
        ffinder_query_engine::synthetic_corpus("medium"),
    );
    let (_, metrics) = ffinder_query_engine::evaluate_query_with_metrics(
        &engine,
        &parse_query("zzzzz").unwrap(),
        PageRequest::new(0, 10),
        &CancellationToken::new(),
    )
    .unwrap();
    assert_eq!(metrics.evaluated_documents, 0);
}

#[test]
fn repeated_trigrams_across_name_and_path_do_not_duplicate_paginated_results() {
    let documents = (1..=12)
        .map(|id| {
            SearchDocument::new(
                ItemId::new(id),
                format!("C:/aaaaa/aaaaa-{id}.txt"),
                format!("aaaaa-{id}.txt"),
                ItemKind::File,
                1,
                20240101,
            )
        })
        .collect();
    let engine = QueryEngine::build(SnapshotGeneration::new(1), documents);
    let query = parse_query("aaaaa ext:txt -aaaaa-3").unwrap();
    let page = evaluate_query(
        &engine,
        &query,
        PageRequest::new(2, 3),
        &CancellationToken::new(),
    )
    .unwrap();
    assert_eq!(page.item_ids(), [11, 12, 2].map(ItemId::new));
    assert_eq!(page.next_offset(), Some(5));
}

fn evaluated_for(query: &str, page: PageRequest) -> (SearchResultPage, usize) {
    let engine = QueryEngine::build(
        SnapshotGeneration::new(1),
        ffinder_query_engine::synthetic_corpus("medium"),
    );
    let (page, metrics) = ffinder_query_engine::evaluate_query_with_metrics(
        &engine,
        &parse_query(query).unwrap(),
        page,
        &CancellationToken::new(),
    )
    .unwrap();
    (page, metrics.evaluated_documents)
}

#[test]
fn full_page_stops_after_proving_another_match_exists() {
    let (page, evaluated) = evaluated_for("type:file", PageRequest::new(5, 10));
    assert_eq!(page.rows().len(), 10);
    assert_eq!(page.next_offset(), Some(15));
    assert_eq!(evaluated, 16);
}

#[test]
fn page_ending_on_the_last_match_has_no_next_offset() {
    let (page, evaluated) = evaluated_for("type:file", PageRequest::new(246, 10));
    assert_eq!(page.rows().len(), 10);
    assert_eq!(page.next_offset(), None);
    assert_eq!(evaluated, 256);
}

#[test]
fn path_filter_uses_the_trigram_index() {
    let (page, evaluated) = evaluated_for(r"path:FIXTURE\0042", PageRequest::new(0, 10));
    assert_eq!(page.item_ids(), [ItemId::new(43)]);
    assert!(evaluated < 256, "visited {evaluated} documents");
}

#[test]
fn negated_path_filter_ignores_case_and_separator_style() {
    let (page, _) = evaluated_for(r"-path:FIXTURE\0000", PageRequest::new(0, 1));
    assert_eq!(page.item_ids(), [ItemId::new(2)]);
}

#[test]
fn file_categories_extension_lists_and_size_units_find_the_same_files() {
    let file = |id, name: &str, size| {
        SearchDocument::new(
            ItemId::new(id),
            format!("C:/files/{name}"),
            name,
            ItemKind::File,
            size,
            20260701,
        )
    };
    let engine = QueryEngine::build(
        SnapshotGeneration::new(1),
        vec![
            file(1, "beach.JPG", 2_500_000),
            file(2, "icon.png", 900),
            file(3, "report.pdf", 1_000_000),
            file(4, "jpg", 0),
        ],
    );
    let found = |query: &str| {
        evaluate_query(
            &engine,
            &parse_query(query).unwrap(),
            PageRequest::new(0, 10),
            &CancellationToken::new(),
        )
        .unwrap()
        .rows()
        .iter()
        .map(|row| row.path().trim_start_matches("C:/files/").to_owned())
        .collect::<Vec<_>>()
    };
    assert_eq!(found("type:picture"), ["beach.JPG", "icon.png"]);
    assert_eq!(found("-type:picture"), ["jpg", "report.pdf"]);
    assert_eq!(found("ext:pdf,.jpg"), ["beach.JPG", "report.pdf"]);
    assert_eq!(found("size:>=1MB"), ["beach.JPG", "report.pdf"]);
    assert_eq!(found("size:1kb..2.4mb"), ["report.pdf"]);
    for invalid in [
        "type:unknown",
        "size:>MB",
        "size:>-1MB",
        "size:>1XB",
        "size:>infMB",
    ] {
        assert!(parse_query(invalid).is_err(), "{invalid}");
    }
}
