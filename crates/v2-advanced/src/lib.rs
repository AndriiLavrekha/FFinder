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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IsolationMode {
    OutOfProcess,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExtractorWorkerPolicy {
    isolation_mode: IsolationMode,
    max_file_bytes: u64,
    timeout_ms: u64,
    memory_limit_bytes: u64,
    archive_depth_limit: u32,
    allowed_extensions: &'static [&'static str],
}

impl ExtractorWorkerPolicy {
    #[must_use]
    pub const fn phase11_default() -> Self {
        Self {
            isolation_mode: IsolationMode::OutOfProcess,
            max_file_bytes: 16 * 1024 * 1024,
            timeout_ms: 2_000,
            memory_limit_bytes: 128 * 1024 * 1024,
            archive_depth_limit: 0,
            allowed_extensions: &["txt", "md", "log"],
        }
    }

    #[must_use]
    pub const fn isolation_mode(&self) -> IsolationMode {
        self.isolation_mode
    }

    #[must_use]
    pub const fn max_file_bytes(&self) -> u64 {
        self.max_file_bytes
    }

    #[must_use]
    pub const fn timeout_ms(&self) -> u64 {
        self.timeout_ms
    }

    #[must_use]
    pub const fn memory_limit_bytes(&self) -> u64 {
        self.memory_limit_bytes
    }

    #[must_use]
    pub const fn archive_depth_limit(&self) -> u32 {
        self.archive_depth_limit
    }

    #[must_use]
    pub fn allows_extension(&self, extension: &str) -> bool {
        let extension = normalize_extension(extension);
        self.allowed_extensions.contains(&extension.as_str())
    }

    #[must_use]
    pub fn evaluate_request(&self, request: &ExtractorRequest) -> ExtractorRequestDecision {
        let mut reasons = Vec::new();
        if !self.allows_extension(request.extension()) {
            reasons.push("extension_not_allowed");
        }
        if request.file_bytes() > self.max_file_bytes {
            reasons.push("file_too_large");
        }
        if request.archive_depth() > self.archive_depth_limit {
            reasons.push("archive_depth_exceeded");
        }

        if reasons.is_empty() {
            ExtractorRequestDecision::allowed()
        } else {
            ExtractorRequestDecision::rejected(reasons)
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExtractorRequest {
    extension: String,
    file_bytes: u64,
    archive_depth: u32,
}

impl ExtractorRequest {
    #[must_use]
    pub fn new(extension: impl AsRef<str>, file_bytes: u64, archive_depth: u32) -> Self {
        Self {
            extension: normalize_extension(extension.as_ref()),
            file_bytes,
            archive_depth,
        }
    }

    #[must_use]
    pub fn extension(&self) -> &str {
        &self.extension
    }

    #[must_use]
    pub const fn file_bytes(&self) -> u64 {
        self.file_bytes
    }

    #[must_use]
    pub const fn archive_depth(&self) -> u32 {
        self.archive_depth
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExtractorRequestDecision {
    state: ExtractorRequestDecisionState,
    runtime_started: bool,
    reasons: Vec<&'static str>,
}

impl ExtractorRequestDecision {
    fn allowed() -> Self {
        Self {
            state: ExtractorRequestDecisionState::Allowed,
            runtime_started: false,
            reasons: Vec::new(),
        }
    }

    #[must_use]
    pub fn rejected(reasons: Vec<&'static str>) -> Self {
        Self {
            state: ExtractorRequestDecisionState::Rejected,
            runtime_started: false,
            reasons,
        }
    }

    #[must_use]
    pub const fn is_allowed(&self) -> bool {
        matches!(self.state, ExtractorRequestDecisionState::Allowed)
    }

    #[must_use]
    pub const fn is_rejected(&self) -> bool {
        matches!(self.state, ExtractorRequestDecisionState::Rejected)
    }

    #[must_use]
    pub const fn runtime_started(&self) -> bool {
        self.runtime_started
    }

    #[must_use]
    pub fn reasons(&self) -> &[&'static str] {
        &self.reasons
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ExtractorRequestDecisionState {
    Allowed,
    Rejected,
}

fn normalize_extension(extension: &str) -> String {
    extension.trim_start_matches('.').to_ascii_lowercase()
}
