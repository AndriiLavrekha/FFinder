//! Phase 11 advanced and enterprise model boundaries for FFinder.

#![forbid(unsafe_code)]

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

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AdminPolicyInput {
    opted_in_capabilities: Vec<AdvancedCapability>,
}

impl AdminPolicyInput {
    #[must_use]
    pub fn with_opt_in(mut self, capability: AdvancedCapability) -> Self {
        if !self.opted_in_capabilities.contains(&capability) {
            self.opted_in_capabilities.push(capability);
        }
        self
    }

    fn is_opted_in(&self, capability: AdvancedCapability) -> bool {
        self.opted_in_capabilities.contains(&capability)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdvancedAdminPolicySurface {
    entries: Vec<AdminPolicyEntry>,
    blocked_capabilities: Vec<AdvancedCapability>,
    prototype_allowed_capabilities: Vec<AdvancedCapability>,
}

impl AdvancedAdminPolicySurface {
    #[must_use]
    pub fn from_gates(
        gates: impl IntoIterator<Item = CapabilityGate>,
        input: AdminPolicyInput,
    ) -> Self {
        let mut entries = Vec::new();
        let mut blocked_capabilities = Vec::new();
        let mut prototype_allowed_capabilities = Vec::new();

        for gate in gates {
            let capability = gate.capability();
            let decision = gate.evaluate(CapabilityGateInput {
                explicit_opt_in: input.is_opted_in(capability),
            });
            if decision.is_blocked() {
                blocked_capabilities.push(capability);
            }
            if decision.is_prototype_allowed() {
                prototype_allowed_capabilities.push(capability);
            }
            entries.push(AdminPolicyEntry {
                capability,
                decision,
            });
        }

        Self {
            entries,
            blocked_capabilities,
            prototype_allowed_capabilities,
        }
    }

    #[must_use]
    pub fn entries(&self) -> &[AdminPolicyEntry] {
        &self.entries
    }

    #[must_use]
    pub fn entry_for(&self, capability: AdvancedCapability) -> Option<&AdminPolicyEntry> {
        self.entries
            .iter()
            .find(|entry| entry.capability == capability)
    }

    #[must_use]
    pub fn blocked_capabilities(&self) -> &[AdvancedCapability] {
        &self.blocked_capabilities
    }

    #[must_use]
    pub fn prototype_allowed_capabilities(&self) -> &[AdvancedCapability] {
        &self.prototype_allowed_capabilities
    }

    #[must_use]
    pub fn any_runtime_enabled(&self) -> bool {
        self.entries.iter().any(AdminPolicyEntry::runtime_enabled)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdminPolicyEntry {
    capability: AdvancedCapability,
    decision: CapabilityGateDecision,
}

impl AdminPolicyEntry {
    #[must_use]
    pub const fn capability(&self) -> AdvancedCapability {
        self.capability
    }

    #[must_use]
    pub const fn is_blocked(&self) -> bool {
        self.decision.is_blocked()
    }

    #[must_use]
    pub const fn is_prototype_allowed(&self) -> bool {
        self.decision.is_prototype_allowed()
    }

    #[must_use]
    pub const fn runtime_enabled(&self) -> bool {
        self.decision.runtime_enabled()
    }

    #[must_use]
    pub fn reasons(&self) -> &[&'static str] {
        self.decision.reasons()
    }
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

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct HashTaskId(u64);

impl HashTaskId {
    #[must_use]
    pub const fn new(raw: u64) -> Self {
        Self(raw)
    }

    #[must_use]
    pub const fn raw(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HashCandidate {
    logical_path: String,
    file_bytes: u64,
}

impl HashCandidate {
    #[must_use]
    pub fn new(logical_path: impl Into<String>, file_bytes: u64) -> Self {
        Self {
            logical_path: logical_path.into(),
            file_bytes,
        }
    }

    #[must_use]
    pub fn logical_path(&self) -> &str {
        &self.logical_path
    }

    #[must_use]
    pub const fn file_bytes(&self) -> u64 {
        self.file_bytes
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HashDigest {
    value: String,
}

impl HashDigest {
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        Self {
            value: value.into(),
        }
    }

    #[must_use]
    pub fn value(&self) -> &str {
        &self.value
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HashQueueConfig {
    max_queued: usize,
    max_in_flight: usize,
    max_file_bytes: u64,
    max_queued_bytes: u64,
}

impl HashQueueConfig {
    #[must_use]
    pub const fn phase11_default() -> Self {
        Self {
            max_queued: 1024,
            max_in_flight: 2,
            max_file_bytes: 1024 * 1024 * 1024,
            max_queued_bytes: 8 * 1024 * 1024 * 1024,
        }
    }

    #[must_use]
    pub const fn new(
        max_queued: usize,
        max_in_flight: usize,
        max_file_bytes: u64,
        max_queued_bytes: u64,
    ) -> Self {
        Self {
            max_queued,
            max_in_flight,
            max_file_bytes,
            max_queued_bytes,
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

    #[must_use]
    pub const fn max_file_bytes(&self) -> u64 {
        self.max_file_bytes
    }

    #[must_use]
    pub const fn max_queued_bytes(&self) -> u64 {
        self.max_queued_bytes
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HashQueueDecision {
    state: HashQueueDecisionState,
    runtime_started: bool,
    reasons: Vec<&'static str>,
}

impl HashQueueDecision {
    #[must_use]
    pub fn queued() -> Self {
        Self {
            state: HashQueueDecisionState::Queued,
            runtime_started: false,
            reasons: Vec::new(),
        }
    }

    #[must_use]
    pub fn rejected(reasons: Vec<&'static str>) -> Self {
        Self {
            state: HashQueueDecisionState::Rejected,
            runtime_started: false,
            reasons,
        }
    }

    #[must_use]
    pub const fn is_queued(&self) -> bool {
        matches!(self.state, HashQueueDecisionState::Queued)
    }

    #[must_use]
    pub const fn is_rejected(&self) -> bool {
        matches!(self.state, HashQueueDecisionState::Rejected)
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
enum HashQueueDecisionState {
    Queued,
    Rejected,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HashCancellationDecision {
    state: HashCancellationDecisionState,
}

impl HashCancellationDecision {
    fn queued() -> Self {
        Self {
            state: HashCancellationDecisionState::Queued,
        }
    }

    fn running() -> Self {
        Self {
            state: HashCancellationDecisionState::Running,
        }
    }

    fn not_found() -> Self {
        Self {
            state: HashCancellationDecisionState::NotFound,
        }
    }

    #[must_use]
    pub const fn is_queued_cancellation(&self) -> bool {
        matches!(self.state, HashCancellationDecisionState::Queued)
    }

    #[must_use]
    pub const fn is_running_cancellation(&self) -> bool {
        matches!(self.state, HashCancellationDecisionState::Running)
    }

    #[must_use]
    pub const fn is_not_found(&self) -> bool {
        matches!(self.state, HashCancellationDecisionState::NotFound)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum HashCancellationDecisionState {
    Queued,
    Running,
    NotFound,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HashQueue {
    config: HashQueueConfig,
    queued: VecDeque<HashTask>,
    queued_bytes: u64,
    in_flight: Vec<HashTask>,
    completed: Vec<CompletedHashTask>,
    failed: Vec<FailedHashTask>,
    runtime_started: bool,
}

impl HashQueue {
    #[must_use]
    pub fn new(config: HashQueueConfig) -> Self {
        Self {
            config,
            queued: VecDeque::new(),
            queued_bytes: 0,
            in_flight: Vec::new(),
            completed: Vec::new(),
            failed: Vec::new(),
            runtime_started: false,
        }
    }

    #[must_use]
    pub fn enqueue(&mut self, id: HashTaskId, candidate: HashCandidate) -> HashQueueDecision {
        if candidate.file_bytes() > self.config.max_file_bytes {
            return HashQueueDecision::rejected(vec!["file_too_large"]);
        }
        if self.queued.len() >= self.config.max_queued {
            return HashQueueDecision::rejected(vec!["queue_full"]);
        }
        if self.queued_bytes.saturating_add(candidate.file_bytes()) > self.config.max_queued_bytes {
            return HashQueueDecision::rejected(vec!["queue_byte_budget_exceeded"]);
        }

        self.queued_bytes += candidate.file_bytes();
        self.queued.push_back(HashTask {
            id,
            candidate,
            cancellation_requested: false,
        });
        HashQueueDecision::queued()
    }

    #[must_use]
    pub fn dispatch_next_with_budget(&mut self, byte_budget: u64) -> Option<HashTaskId> {
        if self.in_flight.len() >= self.config.max_in_flight {
            return None;
        }
        let task = self.queued.front()?;
        if task.candidate.file_bytes() > byte_budget {
            return None;
        }

        let task = self.queued.pop_front()?;
        self.queued_bytes -= task.candidate.file_bytes();
        let id = task.id;
        self.in_flight.push(task);
        Some(id)
    }

    pub fn complete(&mut self, id: HashTaskId, digest: HashDigest) {
        if self.remove_in_flight(id).is_some() {
            self.completed.push(CompletedHashTask { id, digest });
        }
    }

    pub fn fail(&mut self, id: HashTaskId, reason: &'static str) {
        if self.remove_in_flight(id).is_some() {
            self.failed.push(FailedHashTask {
                id,
                reasons: vec![reason],
            });
        }
    }

    #[must_use]
    pub fn cancel(&mut self, id: HashTaskId) -> HashCancellationDecision {
        if let Some(index) = self.queued.iter().position(|task| task.id == id) {
            if let Some(task) = self.queued.remove(index) {
                self.queued_bytes -= task.candidate.file_bytes();
            }
            return HashCancellationDecision::queued();
        }

        if let Some(task) = self.in_flight.iter_mut().find(|task| task.id == id) {
            task.cancellation_requested = true;
            return HashCancellationDecision::running();
        }

        HashCancellationDecision::not_found()
    }

    #[must_use]
    pub fn contains(&self, id: HashTaskId) -> bool {
        self.queued.iter().any(|task| task.id == id)
            || self.in_flight.iter().any(|task| task.id == id)
    }

    #[must_use]
    pub fn is_cancellation_requested(&self, id: HashTaskId) -> bool {
        self.in_flight
            .iter()
            .any(|task| task.id == id && task.cancellation_requested)
    }

    #[must_use]
    pub fn failed_reasons(&self, id: HashTaskId) -> Option<&[&'static str]> {
        self.failed
            .iter()
            .find(|task| task.id == id)
            .map(|task| task.reasons.as_slice())
    }

    #[must_use]
    pub fn duplicate_groups(&self) -> Vec<Vec<HashTaskId>> {
        let mut groups = Vec::new();
        for completed in &self.completed {
            if groups
                .iter()
                .any(|group: &Vec<HashTaskId>| group.contains(&completed.id))
            {
                continue;
            }

            let group: Vec<_> = self
                .completed
                .iter()
                .filter(|candidate| candidate.digest == completed.digest)
                .map(|candidate| candidate.id)
                .collect();
            if group.len() > 1 {
                groups.push(group);
            }
        }
        groups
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

    fn remove_in_flight(&mut self, id: HashTaskId) -> Option<HashTask> {
        let index = self.in_flight.iter().position(|task| task.id == id)?;
        Some(self.in_flight.remove(index))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct HashTask {
    id: HashTaskId,
    candidate: HashCandidate,
    cancellation_requested: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct CompletedHashTask {
    id: HashTaskId,
    digest: HashDigest,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct FailedHashTask {
    id: HashTaskId,
    reasons: Vec<&'static str>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LocalApiPolicy {
    loopback_only: bool,
    requires_authentication: bool,
    remote_bind_allowed: bool,
    max_request_bytes: u64,
    max_requests_per_minute: u32,
    runtime_started: bool,
}

impl LocalApiPolicy {
    #[must_use]
    pub const fn phase11_default() -> Self {
        Self {
            loopback_only: true,
            requires_authentication: true,
            remote_bind_allowed: false,
            max_request_bytes: 1024 * 1024,
            max_requests_per_minute: 60,
            runtime_started: false,
        }
    }

    #[must_use]
    pub const fn loopback_only(&self) -> bool {
        self.loopback_only
    }

    #[must_use]
    pub const fn requires_authentication(&self) -> bool {
        self.requires_authentication
    }

    #[must_use]
    pub const fn remote_bind_allowed(&self) -> bool {
        self.remote_bind_allowed
    }

    #[must_use]
    pub const fn max_request_bytes(&self) -> u64 {
        self.max_request_bytes
    }

    #[must_use]
    pub const fn max_requests_per_minute(&self) -> u32 {
        self.max_requests_per_minute
    }

    #[must_use]
    pub const fn runtime_started(&self) -> bool {
        self.runtime_started
    }

    #[must_use]
    pub fn evaluate_request(&self, request: &LocalApiRequest) -> LocalApiRequestDecision {
        let mut reasons = Vec::new();
        if self.loopback_only && !self.remote_bind_allowed && !is_loopback_host(request.bind_host())
        {
            reasons.push("remote_bind_rejected");
        }
        if self.requires_authentication && !request.authenticated() {
            reasons.push("authentication_missing");
        }
        if request.request_bytes() > self.max_request_bytes {
            reasons.push("request_too_large");
        }
        if request.requests_in_current_minute() > self.max_requests_per_minute {
            reasons.push("rate_limit_exceeded");
        }

        if reasons.is_empty() {
            LocalApiRequestDecision::allowed()
        } else {
            LocalApiRequestDecision::rejected(reasons)
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LocalApiRequest {
    bind_host: String,
    authenticated: bool,
    request_bytes: u64,
    requests_in_current_minute: u32,
}

impl LocalApiRequest {
    #[must_use]
    pub fn new(
        bind_host: impl Into<String>,
        authenticated: bool,
        request_bytes: u64,
        requests_in_current_minute: u32,
    ) -> Self {
        Self {
            bind_host: bind_host.into(),
            authenticated,
            request_bytes,
            requests_in_current_minute,
        }
    }

    #[must_use]
    pub fn bind_host(&self) -> &str {
        &self.bind_host
    }

    #[must_use]
    pub const fn authenticated(&self) -> bool {
        self.authenticated
    }

    #[must_use]
    pub const fn request_bytes(&self) -> u64 {
        self.request_bytes
    }

    #[must_use]
    pub const fn requests_in_current_minute(&self) -> u32 {
        self.requests_in_current_minute
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LocalApiRequestDecision {
    state: LocalApiRequestDecisionState,
    runtime_started: bool,
    reasons: Vec<&'static str>,
}

impl LocalApiRequestDecision {
    fn allowed() -> Self {
        Self {
            state: LocalApiRequestDecisionState::Allowed,
            runtime_started: false,
            reasons: Vec::new(),
        }
    }

    #[must_use]
    pub fn rejected(reasons: Vec<&'static str>) -> Self {
        Self {
            state: LocalApiRequestDecisionState::Rejected,
            runtime_started: false,
            reasons,
        }
    }

    #[must_use]
    pub const fn is_allowed(&self) -> bool {
        matches!(self.state, LocalApiRequestDecisionState::Allowed)
    }

    #[must_use]
    pub const fn is_rejected(&self) -> bool {
        matches!(self.state, LocalApiRequestDecisionState::Rejected)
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
enum LocalApiRequestDecisionState {
    Allowed,
    Rejected,
}

fn is_loopback_host(host: &str) -> bool {
    let host = host.trim().trim_start_matches('[').trim_end_matches(']');
    matches!(host, "127.0.0.1" | "::1" | "localhost")
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum PluginCapability {
    ReadSearchResults,
    ReadDiagnostics,
    MutateIndex,
    RemoteNetwork,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PluginManifest {
    plugin_id: String,
    sdk_version: u32,
    signed: bool,
    reviewed: bool,
    requested_capabilities: Vec<PluginCapability>,
}

impl PluginManifest {
    #[must_use]
    pub fn new(
        plugin_id: impl Into<String>,
        sdk_version: u32,
        signed: bool,
        reviewed: bool,
        requested_capabilities: Vec<PluginCapability>,
    ) -> Self {
        Self {
            plugin_id: plugin_id.into(),
            sdk_version,
            signed,
            reviewed,
            requested_capabilities,
        }
    }

    #[must_use]
    pub fn plugin_id(&self) -> &str {
        &self.plugin_id
    }

    #[must_use]
    pub const fn sdk_version(&self) -> u32 {
        self.sdk_version
    }

    #[must_use]
    pub const fn signed(&self) -> bool {
        self.signed
    }

    #[must_use]
    pub const fn reviewed(&self) -> bool {
        self.reviewed
    }

    #[must_use]
    pub fn requested_capabilities(&self) -> &[PluginCapability] {
        &self.requested_capabilities
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PluginPolicy {
    plugins_enabled: bool,
    supported_sdk_version: u32,
    allowed_capabilities: Vec<PluginCapability>,
    runtime_loaded: bool,
}

impl PluginPolicy {
    #[must_use]
    pub fn phase11_default() -> Self {
        Self {
            plugins_enabled: false,
            supported_sdk_version: 1,
            allowed_capabilities: vec![
                PluginCapability::ReadSearchResults,
                PluginCapability::ReadDiagnostics,
            ],
            runtime_loaded: false,
        }
    }

    #[must_use]
    pub fn phase11_prototype_enabled() -> Self {
        Self {
            plugins_enabled: true,
            ..Self::phase11_default()
        }
    }

    #[must_use]
    pub const fn plugins_enabled(&self) -> bool {
        self.plugins_enabled
    }

    #[must_use]
    pub const fn supported_sdk_version(&self) -> u32 {
        self.supported_sdk_version
    }

    #[must_use]
    pub fn allowed_capabilities(&self) -> &[PluginCapability] {
        &self.allowed_capabilities
    }

    #[must_use]
    pub const fn runtime_loaded(&self) -> bool {
        self.runtime_loaded
    }

    #[must_use]
    pub fn evaluate_manifest(&self, manifest: &PluginManifest) -> PluginPolicyDecision {
        let mut reasons = Vec::new();
        if !self.plugins_enabled {
            reasons.push("plugins_disabled");
        }
        if !manifest.signed() {
            reasons.push("signature_missing");
        }
        if !manifest.reviewed() {
            reasons.push("manifest_review_missing");
        }
        if manifest.sdk_version() != self.supported_sdk_version {
            reasons.push("unsupported_sdk_version");
        }
        if manifest
            .requested_capabilities()
            .iter()
            .any(|capability| !self.allowed_capabilities.contains(capability))
        {
            reasons.push("capability_not_allowed");
        }

        if reasons.is_empty() {
            PluginPolicyDecision::allowed()
        } else {
            PluginPolicyDecision::rejected(reasons)
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PluginPolicyDecision {
    state: PluginPolicyDecisionState,
    runtime_loaded: bool,
    reasons: Vec<&'static str>,
}

impl PluginPolicyDecision {
    fn allowed() -> Self {
        Self {
            state: PluginPolicyDecisionState::Allowed,
            runtime_loaded: false,
            reasons: Vec::new(),
        }
    }

    #[must_use]
    pub fn rejected(reasons: Vec<&'static str>) -> Self {
        Self {
            state: PluginPolicyDecisionState::Rejected,
            runtime_loaded: false,
            reasons,
        }
    }

    #[must_use]
    pub const fn is_allowed(&self) -> bool {
        matches!(self.state, PluginPolicyDecisionState::Allowed)
    }

    #[must_use]
    pub const fn is_rejected(&self) -> bool {
        matches!(self.state, PluginPolicyDecisionState::Rejected)
    }

    #[must_use]
    pub const fn runtime_loaded(&self) -> bool {
        self.runtime_loaded
    }

    #[must_use]
    pub fn reasons(&self) -> &[&'static str] {
        &self.reasons
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PluginPolicyDecisionState {
    Allowed,
    Rejected,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct AclIdentity {
    stable_id: String,
}

impl AclIdentity {
    #[must_use]
    pub fn new(stable_id: impl Into<String>) -> Self {
        Self {
            stable_id: stable_id.into(),
        }
    }

    #[must_use]
    pub fn stable_id(&self) -> &str {
        &self.stable_id
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AclSnapshot {
    logical_path: String,
    state: AclSnapshotState,
    allowed: Vec<AclIdentity>,
    denied: Vec<AclIdentity>,
}

impl AclSnapshot {
    #[must_use]
    pub fn new(logical_path: impl Into<String>) -> Self {
        Self {
            logical_path: logical_path.into(),
            state: AclSnapshotState::Present,
            allowed: Vec::new(),
            denied: Vec::new(),
        }
    }

    #[must_use]
    pub fn missing(logical_path: impl Into<String>) -> Self {
        Self {
            logical_path: logical_path.into(),
            state: AclSnapshotState::Missing,
            allowed: Vec::new(),
            denied: Vec::new(),
        }
    }

    #[must_use]
    pub fn allow(mut self, identity: AclIdentity) -> Self {
        self.allowed.push(identity);
        self
    }

    #[must_use]
    pub fn deny(mut self, identity: AclIdentity) -> Self {
        self.denied.push(identity);
        self
    }

    #[must_use]
    pub fn logical_path(&self) -> &str {
        &self.logical_path
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum AclSnapshotState {
    Present,
    Missing,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AclAuthorizationRequest {
    identity: AclIdentity,
    snapshot: AclSnapshot,
}

impl AclAuthorizationRequest {
    #[must_use]
    pub const fn new(identity: AclIdentity, snapshot: AclSnapshot) -> Self {
        Self { identity, snapshot }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AclPolicy {
    prototype_only: bool,
    fail_closed: bool,
    claims_acl_correctness: bool,
    runtime_checked_os_acl: bool,
}

impl AclPolicy {
    #[must_use]
    pub const fn phase11_default() -> Self {
        Self {
            prototype_only: true,
            fail_closed: true,
            claims_acl_correctness: false,
            runtime_checked_os_acl: false,
        }
    }

    #[must_use]
    pub const fn prototype_only(&self) -> bool {
        self.prototype_only
    }

    #[must_use]
    pub const fn fail_closed(&self) -> bool {
        self.fail_closed
    }

    #[must_use]
    pub const fn claims_acl_correctness(&self) -> bool {
        self.claims_acl_correctness
    }

    #[must_use]
    pub const fn runtime_checked_os_acl(&self) -> bool {
        self.runtime_checked_os_acl
    }

    #[must_use]
    pub fn evaluate(&self, request: &AclAuthorizationRequest) -> AclAuthorizationDecision {
        if matches!(request.snapshot.state, AclSnapshotState::Missing) {
            return AclAuthorizationDecision::denied(vec!["acl_state_missing"]);
        }
        if request.snapshot.denied.contains(&request.identity) {
            return AclAuthorizationDecision::denied(vec!["identity_explicitly_denied"]);
        }
        if request.snapshot.allowed.contains(&request.identity) {
            return AclAuthorizationDecision::allowed();
        }
        AclAuthorizationDecision::denied(vec!["identity_not_allowed"])
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AclAuthorizationDecision {
    state: AclAuthorizationDecisionState,
    reasons: Vec<&'static str>,
}

impl AclAuthorizationDecision {
    #[must_use]
    pub fn allowed() -> Self {
        Self {
            state: AclAuthorizationDecisionState::Allowed,
            reasons: Vec::new(),
        }
    }

    #[must_use]
    pub fn denied(reasons: Vec<&'static str>) -> Self {
        Self {
            state: AclAuthorizationDecisionState::Denied,
            reasons,
        }
    }

    #[must_use]
    pub const fn is_allowed(&self) -> bool {
        matches!(self.state, AclAuthorizationDecisionState::Allowed)
    }

    #[must_use]
    pub const fn is_denied(&self) -> bool {
        matches!(self.state, AclAuthorizationDecisionState::Denied)
    }

    #[must_use]
    pub fn reasons(&self) -> &[&'static str] {
        &self.reasons
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum AclAuthorizationDecisionState {
    Allowed,
    Denied,
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct AdvancedIndexSchemaVersion(u32);

impl AdvancedIndexSchemaVersion {
    #[must_use]
    pub const fn new(raw: u32) -> Self {
        Self(raw)
    }

    #[must_use]
    pub const fn raw(self) -> u32 {
        self.0
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdvancedIndexMigrationPlanner {
    steps: Vec<AdvancedIndexMigrationStep>,
}

impl AdvancedIndexMigrationPlanner {
    #[must_use]
    pub const fn phase11_default() -> Self {
        Self { steps: Vec::new() }
    }

    #[must_use]
    pub fn with_step(
        mut self,
        from: AdvancedIndexSchemaVersion,
        to: AdvancedIndexSchemaVersion,
    ) -> Self {
        self.steps.push(AdvancedIndexMigrationStep { from, to });
        self
    }

    #[must_use]
    pub fn plan(
        &self,
        current: AdvancedIndexSchemaVersion,
        target: AdvancedIndexSchemaVersion,
        advanced_opt_in_changed: bool,
    ) -> AdvancedIndexMigrationPlan {
        if advanced_opt_in_changed {
            return AdvancedIndexMigrationPlan::rebuild_required("advanced_opt_in_changed");
        }
        if current == target {
            return AdvancedIndexMigrationPlan::use_existing();
        }
        if current > target {
            return AdvancedIndexMigrationPlan::rebuild_required("downgrade_not_supported");
        }

        let mut next = current;
        let mut planned = Vec::new();
        while next < target {
            let Some(step) = self.steps.iter().find(|step| step.from == next) else {
                return AdvancedIndexMigrationPlan::rebuild_required("migration_step_missing");
            };
            if step.to <= step.from || step.to > target {
                return AdvancedIndexMigrationPlan::rebuild_required("migration_step_invalid");
            }
            next = step.to;
            planned.push(next);
        }

        AdvancedIndexMigrationPlan::migrate(planned)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct AdvancedIndexMigrationStep {
    from: AdvancedIndexSchemaVersion,
    to: AdvancedIndexSchemaVersion,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdvancedIndexMigrationPlan {
    state: AdvancedIndexMigrationPlanState,
    runtime_started: bool,
    target_versions: Vec<AdvancedIndexSchemaVersion>,
    reason: Option<&'static str>,
}

impl AdvancedIndexMigrationPlan {
    #[must_use]
    pub fn use_existing() -> Self {
        Self {
            state: AdvancedIndexMigrationPlanState::UseExisting,
            runtime_started: false,
            target_versions: Vec::new(),
            reason: None,
        }
    }

    #[must_use]
    pub fn migrate(target_versions: Vec<AdvancedIndexSchemaVersion>) -> Self {
        Self {
            state: AdvancedIndexMigrationPlanState::Migrate,
            runtime_started: false,
            target_versions,
            reason: None,
        }
    }

    #[must_use]
    pub fn rebuild_required(reason: &'static str) -> Self {
        Self {
            state: AdvancedIndexMigrationPlanState::RebuildRequired,
            runtime_started: false,
            target_versions: Vec::new(),
            reason: Some(reason),
        }
    }

    #[must_use]
    pub const fn is_use_existing(&self) -> bool {
        matches!(self.state, AdvancedIndexMigrationPlanState::UseExisting)
    }

    #[must_use]
    pub const fn is_migrate(&self) -> bool {
        matches!(self.state, AdvancedIndexMigrationPlanState::Migrate)
    }

    #[must_use]
    pub const fn is_rebuild_required(&self) -> bool {
        matches!(self.state, AdvancedIndexMigrationPlanState::RebuildRequired)
    }

    #[must_use]
    pub const fn runtime_started(&self) -> bool {
        self.runtime_started
    }

    #[must_use]
    pub fn target_versions(&self) -> &[AdvancedIndexSchemaVersion] {
        &self.target_versions
    }

    #[must_use]
    pub const fn reason(&self) -> Option<&'static str> {
        self.reason
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum AdvancedIndexMigrationPlanState {
    UseExisting,
    Migrate,
    RebuildRequired,
}
