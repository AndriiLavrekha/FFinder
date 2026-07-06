use ffinder_v2_advanced::{
    ExtractorRequest, ExtractorRequestDecision, ExtractorWorkerPolicy, IsolationMode,
};

#[test]
fn extractor_worker_policy_is_out_of_process_with_bounded_resources() {
    let policy = ExtractorWorkerPolicy::phase11_default();

    assert_eq!(policy.isolation_mode(), IsolationMode::OutOfProcess);
    assert_eq!(policy.max_file_bytes(), 16 * 1024 * 1024);
    assert_eq!(policy.timeout_ms(), 2_000);
    assert_eq!(policy.memory_limit_bytes(), 128 * 1024 * 1024);
    assert_eq!(policy.archive_depth_limit(), 0);
    assert!(policy.allows_extension("txt"));
    assert!(policy.allows_extension(".md"));
    assert!(!policy.allows_extension("exe"));
    assert!(!policy.allows_extension("zip"));
}

#[test]
fn extractor_policy_rejects_oversized_disallowed_or_nested_archive_requests() {
    let policy = ExtractorWorkerPolicy::phase11_default();

    let too_large = policy.evaluate_request(&ExtractorRequest::new("txt", 16 * 1024 * 1024 + 1, 0));
    assert!(too_large.is_rejected());
    assert!(too_large.reasons().contains(&"file_too_large"));

    let executable = policy.evaluate_request(&ExtractorRequest::new("exe", 128, 0));
    assert_eq!(
        executable,
        ExtractorRequestDecision::rejected(vec!["extension_not_allowed"])
    );

    let nested_archive = policy.evaluate_request(&ExtractorRequest::new("md", 128, 1));
    assert_eq!(
        nested_archive,
        ExtractorRequestDecision::rejected(vec!["archive_depth_exceeded"])
    );
}

#[test]
fn extractor_policy_allows_small_allowlisted_text_request_without_enabling_runtime() {
    let policy = ExtractorWorkerPolicy::phase11_default();
    let decision = policy.evaluate_request(&ExtractorRequest::new(".txt", 4096, 0));

    assert!(decision.is_allowed());
    assert!(!decision.runtime_started());
    assert!(decision.reasons().is_empty());
}
