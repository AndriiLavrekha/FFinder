//! Phase 11 advanced and enterprise model boundaries for FFinder.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AdvancedCapability {
    PropertyIndexing,
    ContentIndexing,
    SandboxedExtractorWorkers,
    DuplicateDetection,
    LocalHttpApi,
    RemoteSearch,
    PluginSdk,
    AclAwareMode,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ThreatModelStatus {
    Missing,
    Draft,
    Reviewed,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CapabilityGate {
    capability: AdvancedCapability,
    threat_model_status: ThreatModelStatus,
    requires_explicit_opt_in: bool,
    requires_security_review: bool,
    enabled_by_default: bool,
}

impl CapabilityGate {
    #[must_use]
    pub const fn new(capability: AdvancedCapability) -> Self {
        Self {
            capability,
            threat_model_status: ThreatModelStatus::Missing,
            requires_explicit_opt_in: true,
            requires_security_review: true,
            enabled_by_default: false,
        }
    }

    #[must_use]
    pub const fn capability(&self) -> AdvancedCapability {
        self.capability
    }

    #[must_use]
    pub const fn threat_model_status(&self) -> ThreatModelStatus {
        self.threat_model_status
    }

    #[must_use]
    pub const fn requires_explicit_opt_in(&self) -> bool {
        self.requires_explicit_opt_in
    }

    #[must_use]
    pub const fn requires_security_review(&self) -> bool {
        self.requires_security_review
    }

    #[must_use]
    pub const fn enabled_by_default(&self) -> bool {
        self.enabled_by_default
    }

    #[must_use]
    pub const fn with_threat_model_status(mut self, status: ThreatModelStatus) -> Self {
        self.threat_model_status = status;
        self
    }

    #[must_use]
    pub fn evaluate(&self, input: CapabilityGateInput) -> CapabilityGateDecision {
        let mut reasons = Vec::new();
        if matches!(self.threat_model_status, ThreatModelStatus::Missing) {
            reasons.push("threat_model_missing");
        }
        if self.requires_security_review
            && !matches!(self.threat_model_status, ThreatModelStatus::Reviewed)
        {
            reasons.push("security_review_missing");
        }
        if self.requires_explicit_opt_in && !input.explicit_opt_in {
            reasons.push("explicit_opt_in_missing");
        }

        if reasons.is_empty() {
            CapabilityGateDecision::prototype_allowed()
        } else {
            CapabilityGateDecision::blocked(reasons)
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct CapabilityGateInput {
    explicit_opt_in: bool,
}

impl CapabilityGateInput {
    #[must_use]
    pub const fn explicitly_opted_in() -> Self {
        Self {
            explicit_opt_in: true,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CapabilityGateDecision {
    state: CapabilityGateDecisionState,
    runtime_enabled: bool,
    reasons: Vec<&'static str>,
}

impl CapabilityGateDecision {
    fn blocked(reasons: Vec<&'static str>) -> Self {
        Self {
            state: CapabilityGateDecisionState::Blocked,
            runtime_enabled: false,
            reasons,
        }
    }

    fn prototype_allowed() -> Self {
        Self {
            state: CapabilityGateDecisionState::PrototypeAllowed,
            runtime_enabled: false,
            reasons: Vec::new(),
        }
    }

    #[must_use]
    pub const fn is_blocked(&self) -> bool {
        matches!(self.state, CapabilityGateDecisionState::Blocked)
    }

    #[must_use]
    pub const fn is_prototype_allowed(&self) -> bool {
        matches!(self.state, CapabilityGateDecisionState::PrototypeAllowed)
    }

    #[must_use]
    pub const fn runtime_enabled(&self) -> bool {
        self.runtime_enabled
    }

    #[must_use]
    pub fn reasons(&self) -> &[&'static str] {
        &self.reasons
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CapabilityGateDecisionState {
    Blocked,
    PrototypeAllowed,
}

#[must_use]
pub fn v2_capability_gates() -> Vec<CapabilityGate> {
    [
        AdvancedCapability::PropertyIndexing,
        AdvancedCapability::ContentIndexing,
        AdvancedCapability::SandboxedExtractorWorkers,
        AdvancedCapability::DuplicateDetection,
        AdvancedCapability::LocalHttpApi,
        AdvancedCapability::RemoteSearch,
        AdvancedCapability::PluginSdk,
        AdvancedCapability::AclAwareMode,
    ]
    .into_iter()
    .map(CapabilityGate::new)
    .collect()
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdvancedIndexSchema {
    property_namespace: &'static str,
    content_namespace: &'static str,
    hash_namespace: &'static str,
    core_filename_path_namespace: Option<&'static str>,
}

impl AdvancedIndexSchema {
    #[must_use]
    pub const fn phase11_draft() -> Self {
        Self {
            property_namespace: "advanced.property.v1",
            content_namespace: "advanced.content.v1",
            hash_namespace: "advanced.hash.v1",
            core_filename_path_namespace: None,
        }
    }

    #[must_use]
    pub const fn property_namespace(&self) -> &str {
        self.property_namespace
    }

    #[must_use]
    pub const fn content_namespace(&self) -> &str {
        self.content_namespace
    }

    #[must_use]
    pub const fn hash_namespace(&self) -> &str {
        self.hash_namespace
    }

    #[must_use]
    pub const fn core_filename_path_namespace(&self) -> Option<&str> {
        self.core_filename_path_namespace
    }
}
