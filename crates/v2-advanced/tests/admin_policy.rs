use ffinder_v2_advanced::{
    AdminPolicyInput, AdvancedAdminPolicySurface, AdvancedCapability, CapabilityGate,
    ThreatModelStatus, v2_capability_gates,
};

#[test]
fn admin_policy_surface_reports_default_blocked_capabilities_without_runtime_start() {
    let surface =
        AdvancedAdminPolicySurface::from_gates(v2_capability_gates(), AdminPolicyInput::default());

    assert_eq!(surface.entries().len(), 8);
    assert_eq!(surface.blocked_capabilities().len(), 8);
    assert!(surface.prototype_allowed_capabilities().is_empty());
    assert!(!surface.any_runtime_enabled());

    let remote = surface
        .entry_for(AdvancedCapability::RemoteSearch)
        .expect("remote search should be represented");
    assert!(remote.is_blocked());
    assert!(!remote.runtime_enabled());
    assert!(remote.reasons().contains(&"threat_model_missing"));
    assert!(remote.reasons().contains(&"security_review_missing"));
    assert!(remote.reasons().contains(&"explicit_opt_in_missing"));
}

#[test]
fn admin_policy_surface_allows_only_reviewed_opted_in_capabilities() {
    let gates = vec![
        CapabilityGate::new(AdvancedCapability::ContentIndexing)
            .with_threat_model_status(ThreatModelStatus::Reviewed),
        CapabilityGate::new(AdvancedCapability::PluginSdk),
    ];
    let input = AdminPolicyInput::default().with_opt_in(AdvancedCapability::ContentIndexing);

    let surface = AdvancedAdminPolicySurface::from_gates(gates, input);

    assert_eq!(
        surface.prototype_allowed_capabilities(),
        &[AdvancedCapability::ContentIndexing]
    );
    assert_eq!(
        surface.blocked_capabilities(),
        &[AdvancedCapability::PluginSdk]
    );
    assert!(!surface.any_runtime_enabled());

    let content = surface
        .entry_for(AdvancedCapability::ContentIndexing)
        .expect("content indexing should be represented");
    assert!(content.is_prototype_allowed());
    assert!(content.reasons().is_empty());

    let plugin = surface
        .entry_for(AdvancedCapability::PluginSdk)
        .expect("plugin sdk should be represented");
    assert!(plugin.is_blocked());
    assert!(plugin.reasons().contains(&"threat_model_missing"));
    assert!(plugin.reasons().contains(&"security_review_missing"));
    assert!(plugin.reasons().contains(&"explicit_opt_in_missing"));
}
