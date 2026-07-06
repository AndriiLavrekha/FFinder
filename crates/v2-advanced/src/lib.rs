//! Phase 11 advanced and enterprise model boundaries for FFinder.

use std::collections::VecDeque;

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

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ExtractionTaskId(u64);

impl ExtractionTaskId {
    #[must_use]
    pub const fn new(raw: u64) -> Self {
        Self(raw)
    }

    #[must_use]
    pub const fn raw(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExtractionQueueConfig {
    max_queued: usize,
    max_in_flight: usize,
}

impl ExtractionQueueConfig {
    #[must_use]
    pub const fn phase11_default() -> Self {
        Self {
            max_queued: 128,
            max_in_flight: 2,
        }
    }

    #[must_use]
    pub const fn new(max_queued: usize, max_in_flight: usize) -> Self {
        Self {
            max_queued,
            max_in_flight,
        }
    }

    #[must_use]
    pub const fn max_queued(&self) -> usize {
        self.max_queued
    }

    #[must_use]
    pub const fn max_in_flight(&self) -> usize {
        self.max_in_flight
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExtractionQueueDecision {
    state: ExtractionQueueDecisionState,
    runtime_started: bool,
    reasons: Vec<&'static str>,
}

impl ExtractionQueueDecision {
    #[must_use]
    pub fn queued() -> Self {
        Self {
            state: ExtractionQueueDecisionState::Queued,
            runtime_started: false,
            reasons: Vec::new(),
        }
    }

    #[must_use]
    pub fn rejected(reasons: Vec<&'static str>) -> Self {
        Self {
            state: ExtractionQueueDecisionState::Rejected,
            runtime_started: false,
            reasons,
        }
    }

    #[must_use]
    pub const fn is_queued(&self) -> bool {
        matches!(self.state, ExtractionQueueDecisionState::Queued)
    }

    #[must_use]
    pub const fn is_rejected(&self) -> bool {
        matches!(self.state, ExtractionQueueDecisionState::Rejected)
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
enum ExtractionQueueDecisionState {
    Queued,
    Rejected,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExtractionCancellationDecision {
    state: ExtractionCancellationDecisionState,
}

impl ExtractionCancellationDecision {
    fn queued() -> Self {
        Self {
            state: ExtractionCancellationDecisionState::Queued,
        }
    }

    fn running() -> Self {
        Self {
            state: ExtractionCancellationDecisionState::Running,
        }
    }

    fn not_found() -> Self {
        Self {
            state: ExtractionCancellationDecisionState::NotFound,
        }
    }

    #[must_use]
    pub const fn is_queued_cancellation(&self) -> bool {
        matches!(self.state, ExtractionCancellationDecisionState::Queued)
    }

    #[must_use]
    pub const fn is_running_cancellation(&self) -> bool {
        matches!(self.state, ExtractionCancellationDecisionState::Running)
    }

    #[must_use]
    pub const fn is_not_found(&self) -> bool {
        matches!(self.state, ExtractionCancellationDecisionState::NotFound)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ExtractionCancellationDecisionState {
    Queued,
    Running,
    NotFound,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExtractionQueue {
    config: ExtractionQueueConfig,
    queued: VecDeque<ExtractionTask>,
    in_flight: Vec<ExtractionTask>,
    failed: Vec<ExtractionFailedTask>,
    runtime_started: bool,
}

impl ExtractionQueue {
    #[must_use]
    pub fn new(config: ExtractionQueueConfig) -> Self {
        Self {
            config,
            queued: VecDeque::new(),
            in_flight: Vec::new(),
            failed: Vec::new(),
            runtime_started: false,
        }
    }

    #[must_use]
    pub fn enqueue(
        &mut self,
        id: ExtractionTaskId,
        request: ExtractorRequest,
    ) -> ExtractionQueueDecision {
        if self.queued.len() >= self.config.max_queued {
            return ExtractionQueueDecision::rejected(vec!["queue_full"]);
        }

        self.queued.push_back(ExtractionTask {
            id,
            request,
            cancellation_requested: false,
        });
        ExtractionQueueDecision::queued()
    }

    #[must_use]
    pub fn dispatch_next(&mut self) -> Option<ExtractionTaskId> {
        if self.in_flight.len() >= self.config.max_in_flight {
            return None;
        }

        let task = self.queued.pop_front()?;
        let id = task.id;
        self.in_flight.push(task);
        Some(id)
    }

    pub fn complete(&mut self, id: ExtractionTaskId) {
        self.remove_in_flight(id);
    }

    pub fn fail(&mut self, id: ExtractionTaskId, reason: &'static str) {
        if self.remove_in_flight(id).is_some() {
            self.failed.push(ExtractionFailedTask {
                id,
                reasons: vec![reason],
            });
        }
    }

    #[must_use]
    pub fn cancel(&mut self, id: ExtractionTaskId) -> ExtractionCancellationDecision {
        if let Some(index) = self.queued.iter().position(|task| task.id == id) {
            self.queued.remove(index);
            return ExtractionCancellationDecision::queued();
        }

        if let Some(task) = self.in_flight.iter_mut().find(|task| task.id == id) {
            task.cancellation_requested = true;
            return ExtractionCancellationDecision::running();
        }

        ExtractionCancellationDecision::not_found()
    }

    #[must_use]
    pub fn contains(&self, id: ExtractionTaskId) -> bool {
        self.queued.iter().any(|task| task.id == id)
            || self.in_flight.iter().any(|task| task.id == id)
    }

    #[must_use]
    pub fn is_cancellation_requested(&self, id: ExtractionTaskId) -> bool {
        self.in_flight
            .iter()
            .any(|task| task.id == id && task.cancellation_requested)
    }

    #[must_use]
    pub fn failed_reasons(&self, id: ExtractionTaskId) -> Option<&[&'static str]> {
        self.failed
            .iter()
            .find(|task| task.id == id)
            .map(|task| task.reasons.as_slice())
    }

    #[must_use]
    pub fn queued_len(&self) -> usize {
        self.queued.len()
    }

    #[must_use]
    pub fn in_flight_len(&self) -> usize {
        self.in_flight.len()
    }

    #[must_use]
    pub const fn runtime_started(&self) -> bool {
        self.runtime_started
    }

    fn remove_in_flight(&mut self, id: ExtractionTaskId) -> Option<ExtractionTask> {
        let index = self.in_flight.iter().position(|task| task.id == id)?;
        Some(self.in_flight.remove(index))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ExtractionTask {
    id: ExtractionTaskId,
    request: ExtractorRequest,
    cancellation_requested: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ExtractionFailedTask {
    id: ExtractionTaskId,
    reasons: Vec<&'static str>,
}
