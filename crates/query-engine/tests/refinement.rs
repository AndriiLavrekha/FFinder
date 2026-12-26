use ffinder_core_model::{ItemId, ItemKind, SnapshotGeneration};
use ffinder_query_engine::{
    CancellationToken, FolderPatch, PageRequest, PathCheck, QueryEngine, QueryEvaluationError,
    SearchDocument, SearchResultPage, SearchResultSource, SortField, SortOrder, evaluate_query,
    evaluate_search, parse_query,
};

fn document(id: u64, path: &str, name: &str) -> SearchDocument {
    SearchDocument::new_with_source(
        ItemId::new(id),
        path,
        name,
        ItemKind::File,
        id,
        20261226,
        SearchResultSource::folder_root("files"),
    )
}

fn index() -> QueryEngine {
    let mut documents: Vec<_> = (1..=4_000)
        .map(|id| {
            let prefix = if id <= 40 { "report" } else { "item" };
            let name = format!("{prefix}-{id:04}.txt");
            document(id, &format!("C:/files/{name}"), &name)
        })
        .collect();
    documents.push(document(4001, "C:/files/report-004/other.txt", "other.txt"));
    documents.push(document(4002, "C:/files/alias.txt", "report-004-a"));
    QueryEngine::build(SnapshotGeneration::new(1), documents)
}

fn page(field: SortField) -> PageRequest {
    PageRequest::new(0, 5).sorted(Some(SortOrder {
        field,
        descending: field == SortField::Size,
    }))
}

fn search(engine: &QueryEngine, text: &str, request: PageRequest) -> SearchResultPage {
    evaluate_query(
        engine,
        &parse_query(text).unwrap(),
        request,
        &CancellationToken::new(),
    )
    .unwrap()
}

#[test]
fn narrow_word_checks_only_complete_candidates_and_reranks_hidden_page_hits() {
    let engine = index();
    let first = search(&engine, "ReP", page(SortField::Relevance));
    assert!(!first.item_ids().contains(&ItemId::new(40)));
    let query = parse_query("report-004").unwrap();
    let request = page(SortField::Relevance);
    let preferred = vec!["C:/files/report-0040.txt".to_owned()];
    let fresh = evaluate_search(
        &index(),
        &query,
        request,
        &preferred,
        &CancellationToken::new(),
    )
    .unwrap();
    let narrowed = evaluate_search(
        &engine.clone(),
        &query,
        request,
        &preferred,
        &CancellationToken::with_check_budget(64),
    )
    .expect("only 42 previous matches need checking");
    assert_eq!(narrowed, fresh);
    assert_eq!(
        narrowed.0.item_ids(),
        [ItemId::new(40), ItemId::new(4002), ItemId::new(4001)]
    );
}

#[test]
fn edits_filters_and_alternate_sorts_match_fresh_evaluation() {
    let engine = index();
    for (text, sort) in [
        ("rep", SortField::Name),
        ("report-00", SortField::Size),
        ("report-004", SortField::Name),
        ("report", SortField::Relevance),
        ("report ext:pdf", SortField::Relevance),
        ("report-0", SortField::Path),
        ("-report", SortField::Size),
        ("report-00", SortField::Modified),
        ("path:report-004", SortField::Name),
        ("\"report-004\"", SortField::Relevance),
        ("regex:report", SortField::Size),
        ("report-004/oth", SortField::Relevance),
        ("item", SortField::Name),
    ] {
        assert_eq!(
            search(&engine, text, page(sort)),
            search(&index(), text, page(sort)),
            "{text}"
        );
    }
}

#[test]
fn interrupted_or_partial_search_does_not_publish_a_prefix() {
    let engine = index();
    let request = page(SortField::Relevance);
    let query = parse_query("report").unwrap();
    assert_eq!(
        evaluate_query(
            &engine,
            &query,
            request,
            &CancellationToken::with_check_budget(100)
        ),
        Err(QueryEvaluationError::Cancelled)
    );
    search(&engine, "report", PageRequest::new(0, 2));
    assert_eq!(
        evaluate_query(
            &engine,
            &parse_query("report-004").unwrap(),
            request,
            &CancellationToken::with_check_budget(64)
        ),
        Err(QueryEvaluationError::Cancelled)
    );
    assert_eq!(
        search(&engine, "report-004", request),
        search(&index(), "report-004", request)
    );
}

#[test]
fn overflow_cannot_hide_a_late_hit() {
    let rows = (1..=65_537)
        .map(|id| {
            let name = format!("report-{id:05}");
            document(id, &format!("C:/files/{name}"), &name)
        })
        .collect();
    let engine = QueryEngine::build(SnapshotGeneration::new(1), rows);
    let request = page(SortField::Relevance);
    search(&engine, "report", request);
    assert_eq!(
        search(&engine, "report-65537", request).item_ids(),
        [ItemId::new(65_537)]
    );
}

#[test]
fn cancelling_in_another_partition_does_not_publish_earlier_candidates() {
    let engine = index().rebuild_folder(
        SnapshotGeneration::new(2),
        "second",
        vec![SearchDocument::new_with_source(
            ItemId::new(5000),
            "D:/report.txt",
            "report.txt",
            ItemKind::File,
            0,
            20261226,
            SearchResultSource::folder_root("second"),
        )],
    );
    let request = page(SortField::Relevance);
    let cancelled = |term: &str, budget| {
        evaluate_query(
            &engine,
            &parse_query(term).unwrap(),
            request,
            &CancellationToken::with_check_budget(budget),
        )
    };
    // One entry check, one predicate and 4,002 rows. Stop on partition two.
    assert_eq!(
        cancelled("report", 4_004),
        Err(QueryEvaluationError::Cancelled)
    );
    assert_eq!(
        cancelled("report-004", 64),
        Err(QueryEvaluationError::Cancelled)
    );
}

#[test]
fn replacement_and_overlay_do_not_reuse_hidden_or_missing_rows() {
    let engine = index();
    let request = page(SortField::Name);
    search(&engine, "report", request);
    let generation = SnapshotGeneration::new(2);
    let path = "C:/files/report-0042.txt";
    let added = document(4003, path, "report-0042.txt");
    let changes = vec![
        PathCheck {
            path: "C:/files/report-0040.txt".into(),
            document: None,
            contents: false,
            children: false,
        },
        PathCheck {
            path: path.into(),
            document: Some(added.clone()),
            contents: false,
            children: false,
        },
    ];
    let FolderPatch::Updated(changed) = engine.patch_folder(generation, "files", changes, 5000)
    else {
        panic!("edit should fit");
    };
    let fresh = QueryEngine::build(generation, changed.documents().collect());
    assert_eq!(
        search(&changed, "report-004", request),
        search(&fresh, "report-004", request)
    );
    let replaced = engine.rebuild_folder(generation, "files", vec![added]);
    assert_eq!(
        search(&replaced, "report-004", request).rows()[0].path(),
        path
    );
    assert_eq!(
        search(&engine, "report-004", request),
        search(&index(), "report-004", request)
    );
}

#[test]
fn corrected_query_pages_keep_the_suggestion_and_never_switch_at_end_of_exact_results() {
    let engine = index();
    let sort = Some(SortOrder {
        field: SortField::Relevance,
        descending: false,
    });
    for offset in [0, 5, 35, 40] {
        let request = PageRequest::new(offset, 5).sorted(sort);
        let found = evaluate_search(
            &engine,
            &parse_query("reprot").unwrap(),
            request,
            &[],
            &CancellationToken::new(),
        )
        .unwrap();
        assert_eq!(
            found,
            (search(&index(), "report", request), Some("report".into()))
        );
    }
}
