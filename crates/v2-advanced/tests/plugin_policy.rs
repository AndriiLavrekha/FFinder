use ffinder_v2_advanced::{PluginCapability, PluginManifest, PluginPolicy, PluginPolicyDecision};

#[test]
fn plugin_policy_is_disabled_by_default_and_never_loads_runtime() {
    let policy = PluginPolicy::phase11_default();

    assert!(!policy.plugins_enabled());
    assert_eq!(policy.supported_sdk_version(), 1);
    assert!(!policy.runtime_loaded());

    let manifest = PluginManifest::new(
        "example.plugin",
        1,
        true,
        true,
        vec![PluginCapability::ReadSearchResults],
    );
    assert_eq!(
        policy.evaluate_manifest(&manifest),
        PluginPolicyDecision::rejected(vec!["plugins_disabled"])
    );
}

#[test]
fn plugin_policy_rejects_unsigned_unreviewed_unsupported_or_disallowed_manifests() {
    let policy = PluginPolicy::phase11_prototype_enabled();

    assert_eq!(
        policy.evaluate_manifest(&PluginManifest::new(
            "unsigned.plugin",
            1,
            false,
            true,
            vec![PluginCapability::ReadSearchResults],
        )),
        PluginPolicyDecision::rejected(vec!["signature_missing"])
    );
    assert_eq!(
        policy.evaluate_manifest(&PluginManifest::new(
            "unreviewed.plugin",
            1,
            true,
            false,
            vec![PluginCapability::ReadSearchResults],
        )),
        PluginPolicyDecision::rejected(vec!["manifest_review_missing"])
    );
    assert_eq!(
        policy.evaluate_manifest(&PluginManifest::new(
            "future.plugin",
            2,
            true,
            true,
            vec![PluginCapability::ReadSearchResults],
        )),
        PluginPolicyDecision::rejected(vec!["unsupported_sdk_version"])
    );
    assert_eq!(
        policy.evaluate_manifest(&PluginManifest::new(
            "mutating.plugin",
            1,
            true,
            true,
            vec![PluginCapability::MutateIndex],
        )),
        PluginPolicyDecision::rejected(vec!["capability_not_allowed"])
    );
}

#[test]
fn plugin_policy_allows_reviewed_signed_readonly_manifest_without_loading_code() {
    let policy = PluginPolicy::phase11_prototype_enabled();
    let manifest = PluginManifest::new(
        "readonly.plugin",
        1,
        true,
        true,
        vec![
            PluginCapability::ReadSearchResults,
            PluginCapability::ReadDiagnostics,
        ],
    );

    let decision = policy.evaluate_manifest(&manifest);

    assert!(decision.is_allowed());
    assert!(!decision.runtime_loaded());
    assert!(decision.reasons().is_empty());
}
