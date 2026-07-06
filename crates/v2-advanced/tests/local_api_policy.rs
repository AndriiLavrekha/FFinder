use ffinder_v2_advanced::{LocalApiPolicy, LocalApiRequest, LocalApiRequestDecision};

#[test]
fn local_api_policy_is_loopback_only_authenticated_and_bounded_by_default() {
    let policy = LocalApiPolicy::phase11_default();

    assert!(policy.loopback_only());
    assert!(policy.requires_authentication());
    assert!(!policy.remote_bind_allowed());
    assert_eq!(policy.max_request_bytes(), 1024 * 1024);
    assert_eq!(policy.max_requests_per_minute(), 60);
    assert!(!policy.runtime_started());
}

#[test]
fn local_api_policy_rejects_remote_bind_missing_auth_large_or_rate_limited_requests() {
    let policy = LocalApiPolicy::phase11_default();

    assert_eq!(
        policy.evaluate_request(&LocalApiRequest::new("0.0.0.0", true, 128, 1)),
        LocalApiRequestDecision::rejected(vec!["remote_bind_rejected"])
    );
    assert_eq!(
        policy.evaluate_request(&LocalApiRequest::new("127.0.0.1", false, 128, 1)),
        LocalApiRequestDecision::rejected(vec!["authentication_missing"])
    );
    assert_eq!(
        policy.evaluate_request(&LocalApiRequest::new("::1", true, 1024 * 1024 + 1, 1)),
        LocalApiRequestDecision::rejected(vec!["request_too_large"])
    );
    assert_eq!(
        policy.evaluate_request(&LocalApiRequest::new("localhost", true, 128, 61)),
        LocalApiRequestDecision::rejected(vec!["rate_limit_exceeded"])
    );
}

#[test]
fn local_api_policy_allows_loopback_authenticated_bounded_request_without_starting_server() {
    let policy = LocalApiPolicy::phase11_default();
    let decision = policy.evaluate_request(&LocalApiRequest::new("127.0.0.1", true, 4096, 3));

    assert!(decision.is_allowed());
    assert!(!decision.runtime_started());
    assert!(decision.reasons().is_empty());
}
