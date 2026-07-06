use ffinder_v1_regression::run_v1_regression_suite;

#[test]
fn v1_regression_suite_combines_query_regex_and_local_format_gates() {
    let report = run_v1_regression_suite();

    assert!(report.all_passed());
    assert_eq!(report.gates().len(), 4);
    assert!(
        report
            .gates()
            .iter()
            .any(|gate| gate.name() == "query-budget")
    );
    assert!(
        report
            .gates()
            .iter()
            .any(|gate| gate.name() == "regex-budget")
    );
    assert!(
        report
            .gates()
            .iter()
            .any(|gate| gate.name() == "profile-format-roundtrip")
    );
    assert!(
        report
            .gates()
            .iter()
            .any(|gate| gate.name() == "file-list-format-roundtrip")
    );
}

#[test]
fn v1_regression_suite_exposes_budget_details_for_docs_and_cli() {
    let report = run_v1_regression_suite();

    let query = report
        .gates()
        .iter()
        .find(|gate| gate.name() == "query-budget")
        .expect("query gate should be present");
    assert!(query.passed());
    assert!(query.detail().contains("large"));
    assert!(query.detail().contains("4096/4096"));

    let regex = report
        .gates()
        .iter()
        .find(|gate| gate.name() == "regex-budget")
        .expect("regex gate should be present");
    assert!(regex.passed());
    assert!(regex.detail().contains("regex"));
}
