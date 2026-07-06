use ffinder_v2_advanced::{
    AdvancedCapability, AdvancedIndexSchema, CapabilityGateInput, ThreatModelStatus,
    v2_capability_gates,
};

#[test]
fn phase11_capability_gates_require_threat_model_review_and_explicit_opt_in() {
    let gates = v2_capability_gates();

    assert_eq!(gates.len(), 8);
    assert!(
        gates
            .iter()
            .all(|gate| gate.requires_explicit_opt_in() && !gate.enabled_by_default())
    );

    let remote = gates
        .iter()
        .find(|gate| gate.capability() == AdvancedCapability::RemoteSearch)
        .expect("remote search gate should exist");
    assert!(remote.requires_security_review());
    assert_eq!(remote.threat_model_status(), ThreatModelStatus::Missing);

    let decision = remote.evaluate(CapabilityGateInput::default());
    assert!(decision.is_blocked());
    assert!(decision.reasons().contains(&"threat_model_missing"));
    assert!(decision.reasons().contains(&"explicit_opt_in_missing"));
}

#[test]
fn reviewed_opt_in_capability_allows_prototype_without_enabling_runtime_by_default() {
    let content = v2_capability_gates()
        .into_iter()
        .find(|gate| gate.capability() == AdvancedCapability::ContentIndexing)
        .expect("content indexing gate should exist")
        .with_threat_model_status(ThreatModelStatus::Reviewed);

    let decision = content.evaluate(CapabilityGateInput::explicitly_opted_in());

    assert!(decision.is_prototype_allowed());
    assert!(!decision.runtime_enabled());
    assert!(decision.reasons().is_empty());
}

#[test]
fn advanced_schema_namespaces_property_content_and_hash_indexes_separately() {
    let schema = AdvancedIndexSchema::phase11_draft();

    assert_eq!(schema.property_namespace(), "advanced.property.v1");
    assert_eq!(schema.content_namespace(), "advanced.content.v1");
    assert_eq!(schema.hash_namespace(), "advanced.hash.v1");
    assert!(schema.core_filename_path_namespace().is_none());
}
