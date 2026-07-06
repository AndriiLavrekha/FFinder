use ffinder_v2_advanced::{
    AclAuthorizationDecision, AclAuthorizationRequest, AclIdentity, AclPolicy, AclSnapshot,
};

#[test]
fn acl_policy_is_prototype_only_and_fail_closed_by_default() {
    let policy = AclPolicy::phase11_default();

    assert!(policy.prototype_only());
    assert!(policy.fail_closed());
    assert!(!policy.claims_acl_correctness());
    assert!(!policy.runtime_checked_os_acl());
}

#[test]
fn acl_policy_allows_identity_only_with_explicit_allow_entry() {
    let policy = AclPolicy::phase11_default();
    let snapshot = AclSnapshot::new("C:\\data\\report.txt")
        .allow(AclIdentity::new("S-1-5-21-1000"))
        .deny(AclIdentity::new("S-1-5-21-2000"));

    assert_eq!(
        policy.evaluate(&AclAuthorizationRequest::new(
            AclIdentity::new("S-1-5-21-1000"),
            snapshot.clone(),
        )),
        AclAuthorizationDecision::allowed()
    );
    assert_eq!(
        policy.evaluate(&AclAuthorizationRequest::new(
            AclIdentity::new("S-1-5-21-2000"),
            snapshot,
        )),
        AclAuthorizationDecision::denied(vec!["identity_explicitly_denied"])
    );
}

#[test]
fn acl_policy_fails_closed_for_unknown_identity_or_missing_acl_state() {
    let policy = AclPolicy::phase11_default();

    let snapshot =
        AclSnapshot::new("C:\\data\\report.txt").allow(AclIdentity::new("S-1-5-21-1000"));
    assert_eq!(
        policy.evaluate(&AclAuthorizationRequest::new(
            AclIdentity::new("S-1-5-21-9999"),
            snapshot,
        )),
        AclAuthorizationDecision::denied(vec!["identity_not_allowed"])
    );

    let missing_acl = AclSnapshot::missing("C:\\data\\secret.txt");
    assert_eq!(
        policy.evaluate(&AclAuthorizationRequest::new(
            AclIdentity::new("S-1-5-21-1000"),
            missing_acl,
        )),
        AclAuthorizationDecision::denied(vec!["acl_state_missing"])
    );
}
