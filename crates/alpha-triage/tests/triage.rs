use ffinder_alpha_triage::{AlphaIssue, AlphaIssueCategory, AlphaIssueSeverity, AlphaTriageReport};

#[test]
fn classifies_alpha_issues_into_phase10_categories_and_v1_blockers() {
    let issues = vec![
        AlphaIssue::new(
            "A-1",
            AlphaIssueCategory::Correctness,
            AlphaIssueSeverity::Critical,
            "query returns stale deleted rows",
        )
        .expect("valid issue"),
        AlphaIssue::new(
            "A-2",
            AlphaIssueCategory::Ux,
            AlphaIssueSeverity::Medium,
            "diagnostics label is unclear",
        )
        .expect("valid issue"),
        AlphaIssue::new(
            "A-3",
            AlphaIssueCategory::Feature,
            AlphaIssueSeverity::Low,
            "add optional dark mode",
        )
        .expect("valid issue"),
    ];

    let report = AlphaTriageReport::from_issues(issues);

    assert_eq!(report.total_issues(), 3);
    assert_eq!(report.count_for(AlphaIssueCategory::Correctness), 1);
    assert_eq!(report.count_for(AlphaIssueCategory::Performance), 0);
    assert_eq!(report.count_for(AlphaIssueCategory::Ux), 1);
    assert_eq!(report.count_for(AlphaIssueCategory::Packaging), 0);
    assert_eq!(report.count_for(AlphaIssueCategory::Feature), 1);
    assert_eq!(report.high_priority_count(), 1);
    assert!(report.blocks_v1_candidate());
}

#[test]
fn rejects_unknown_alpha_issue_category_or_severity() {
    assert_eq!(
        AlphaIssueCategory::parse("not-a-category"),
        Err("unknown alpha issue category: not-a-category".to_owned())
    );
    assert_eq!(
        AlphaIssueSeverity::parse("urgent"),
        Err("unknown alpha issue severity: urgent".to_owned())
    );
}

#[test]
fn lower_priority_feature_and_ux_issues_do_not_block_v1_candidate() {
    let report = AlphaTriageReport::from_issues(vec![
        AlphaIssue::new(
            "A-4",
            AlphaIssueCategory::Ux,
            AlphaIssueSeverity::High,
            "toolbar ordering is awkward",
        )
        .expect("valid issue"),
        AlphaIssue::new(
            "A-5",
            AlphaIssueCategory::Feature,
            AlphaIssueSeverity::Medium,
            "support another exported report",
        )
        .expect("valid issue"),
    ]);

    assert_eq!(report.high_priority_count(), 1);
    assert!(!report.blocks_v1_candidate());
}
