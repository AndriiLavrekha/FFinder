//! IPC protocol and service-core boundaries for FFinder.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
#[cfg(windows)]
use std::ffi::c_void;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
#[cfg(windows)]
use std::ptr::{null, null_mut};
#[cfg(windows)]
use std::sync::{
    Arc,
    mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TrySendError},
};
#[cfg(all(windows, feature = "test-dispatch-barrier"))]
use std::sync::{Mutex, OnceLock};
#[cfg(windows)]
use std::thread::{self, JoinHandle};
use std::time::Duration;
#[cfg(windows)]
use std::time::Instant;
use std::time::{SystemTime, UNIX_EPOCH};

use ffinder_core_model::{ItemId, SnapshotGeneration};
use ffinder_diagnostics::{
    DiagnosticEvent, DiagnosticEventKind, DiagnosticReason, DiagnosticRootId, DiagnosticSubject,
    HealthTimeline, HealthTimelineStore, MAX_HEALTH_EVENTS,
};
use ffinder_folder_index::{
    FolderConfigStoreError, FolderRootConfig, FolderRootConfigStore, FolderRootId,
    FolderRootState as ScannedFolderRootState, FolderScanCancellation, FolderScanOptions,
    scan_folder_root,
};
use ffinder_query_engine::{
    CancellationToken, PageRequest, QueryEngine, SearchDocument, SearchResultRow,
    SearchResultSource, evaluate_query, parse_query,
};

pub const CURRENT_PROTOCOL_VERSION: u8 = 3;
pub const MINIMUM_PROTOCOL_VERSION: u8 = 1;
pub const MAX_REQUEST_BYTES: usize = 64 * 1024;
#[cfg(windows)]
const DEFAULT_TRANSPORT_REQUEST_ID: RequestId = RequestId::new(1);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct RequestId(u64);

impl RequestId {
    #[must_use]
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClientIdentity {
    sid: String,
}

impl ClientIdentity {
    #[must_use]
    pub fn local_user(sid: impl Into<String>) -> Self {
        Self { sid: sid.into() }
    }

    #[must_use]
    pub fn service() -> Self {
        Self::local_user("SERVICE")
    }

    #[must_use]
    pub fn sid(&self) -> &str {
        &self.sid
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IpcEnvelope {
    version: u8,
    request_id: RequestId,
    client_identity: ClientIdentity,
    payload: IpcPayload,
}

impl IpcEnvelope {
    #[must_use]
    pub fn request(
        request_id: RequestId,
        client_identity: ClientIdentity,
        request: IpcRequest,
    ) -> Self {
        Self {
            version: CURRENT_PROTOCOL_VERSION,
            request_id,
            client_identity,
            payload: IpcPayload::Request(request),
        }
    }

    #[must_use]
    pub fn response(request_id: RequestId, response: IpcResponse) -> Self {
        Self {
            version: CURRENT_PROTOCOL_VERSION,
            request_id,
            client_identity: ClientIdentity::service(),
            payload: IpcPayload::Response(response),
        }
    }

    #[must_use]
    pub const fn version(&self) -> u8 {
        self.version
    }

    #[must_use]
    pub const fn request_id(&self) -> RequestId {
        self.request_id
    }

    #[must_use]
    pub const fn client_identity(&self) -> &ClientIdentity {
        &self.client_identity
    }

    #[must_use]
    pub const fn payload(&self) -> &IpcPayload {
        &self.payload
    }

    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut output = Vec::new();
        output.push(self.version);
        output.extend_from_slice(&self.request_id.get().to_le_bytes());
        write_string(&mut output, self.client_identity.sid());
        encode_payload(&mut output, &self.payload);
        output
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, IpcError> {
        if bytes.len() > MAX_REQUEST_BYTES {
            return Err(IpcError::new(
                IpcErrorCode::RequestTooLarge,
                "IPC message exceeds maximum request size",
            ));
        }
        let mut cursor = ByteCursor::new(bytes);
        let version = cursor.read_u8()?;
        if !(MINIMUM_PROTOCOL_VERSION..=CURRENT_PROTOCOL_VERSION).contains(&version) {
            return Err(IpcError::new(
                IpcErrorCode::UnsupportedVersion,
                "unsupported IPC protocol version",
            ));
        }
        let request_id = RequestId::new(cursor.read_u64()?);
        let client_identity = ClientIdentity::local_user(cursor.read_string()?);
        let payload = decode_payload(&mut cursor)?;
        if !cursor.is_empty() {
            return Err(IpcError::new(
                IpcErrorCode::MalformedMessage,
                "trailing bytes after IPC payload",
            ));
        }
        Ok(Self {
            version,
            request_id,
            client_identity,
            payload,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum IpcPayload {
    Request(IpcRequest),
    Response(IpcResponse),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum IpcRequest {
    Negotiate {
        client_min_version: u8,
        client_max_version: u8,
    },
    Status,
    Search(SearchRequest),
    Cancel(CancelRequest),
    Rebuild(RebuildRequest),
    FolderRoots,
    FolderRootAdd {
        id: String,
        path: String,
    },
    FolderRootRemove {
        id: String,
    },
    FolderRootRebuild {
        id: String,
        force: bool,
    },
    FolderRootWatchEvent {
        id: String,
        kind: FolderRootWatchEventKind,
        path: String,
    },
    FolderRootReconcile {
        id: String,
        force: bool,
    },
    DiagnosticsTimeline,
    PortableChildRestarted,
    Shutdown,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SearchRequest {
    pub query: String,
    pub page: PageSpec,
    pub cancellation_id: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PageSpec {
    pub offset: usize,
    pub limit: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CancelRequest {
    pub cancellation_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RebuildRequest {
    pub target: String,
    pub force: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum IpcResponse {
    Negotiated {
        version: u8,
    },
    Status(StatusResponse),
    Search {
        generation: SnapshotGeneration,
        rows: Vec<SearchResultRow>,
        next_offset: Option<usize>,
    },
    RebuildAccepted {
        target: String,
    },
    FolderRoots {
        roots: Vec<FolderRootStatus>,
    },
    FolderRootChanged {
        root: FolderRootStatus,
    },
    FolderRootRemoved {
        id: String,
    },
    FolderRootRebuilt {
        root: FolderRootStatus,
        generation: SnapshotGeneration,
        indexed_entries: usize,
    },
    FolderRootReconciled {
        root: FolderRootStatus,
        generation: SnapshotGeneration,
        indexed_entries: usize,
    },
    DiagnosticsTimeline {
        timeline: HealthTimeline,
    },
    PortableChildRestartedAccepted,
    Cancelled,
    Error {
        code: IpcErrorCode,
        message: String,
    },
    ShutdownAccepted,
}

impl IpcResponse {
    #[must_use]
    pub const fn error_code(&self) -> Option<IpcErrorCode> {
        match self {
            Self::Error { code, .. } => Some(*code),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StatusResponse {
    pub health: ServiceHealth,
    pub generation: Option<SnapshotGeneration>,
    pub volumes: Vec<String>,
    pub volume_statuses: Vec<VolumeStatus>,
    pub client_sid: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ServiceHealth {
    Starting,
    Ready,
    RebuildRequired,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VolumeFreshness {
    Fresh,
    Replaying,
    Dirty,
    RebuildRequired,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VolumeStatus {
    pub root: String,
    pub freshness: VolumeFreshness,
    pub dirty_reason: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FolderRootFreshness {
    Fresh,
    Stale,
    Offline,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FolderRootWatchEventKind {
    Created,
    Modified,
    Removed,
    Renamed,
    Overflow,
    Offline,
    Online,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FolderRootStatus {
    pub id: String,
    pub path: String,
    pub freshness: FolderRootFreshness,
    pub detail: Option<String>,
}

impl FolderRootStatus {
    #[must_use]
    pub fn fresh(id: impl Into<String>, path: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            path: path.into(),
            freshness: FolderRootFreshness::Fresh,
            detail: None,
        }
    }

    #[must_use]
    pub fn stale(
        id: impl Into<String>,
        path: impl Into<String>,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            path: path.into(),
            freshness: FolderRootFreshness::Stale,
            detail: Some(detail.into()),
        }
    }

    #[must_use]
    pub fn offline(
        id: impl Into<String>,
        path: impl Into<String>,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            path: path.into(),
            freshness: FolderRootFreshness::Offline,
            detail: Some(detail.into()),
        }
    }
}

impl VolumeStatus {
    #[must_use]
    pub fn fresh(root: impl Into<String>) -> Self {
        Self {
            root: root.into(),
            freshness: VolumeFreshness::Fresh,
            dirty_reason: None,
        }
    }

    #[must_use]
    pub fn dirty(
        root: impl Into<String>,
        freshness: VolumeFreshness,
        dirty_reason: impl Into<String>,
    ) -> Self {
        Self {
            root: root.into(),
            freshness,
            dirty_reason: Some(dirty_reason.into()),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IpcErrorCode {
    UnsupportedVersion,
    MalformedMessage,
    RequestTooLarge,
    PageLimitExceeded,
    InvalidQuery,
    SearchCancelled,
    CancellationNotFound,
    PermissionDenied,
    AlreadyExists,
    NotFound,
    Overloaded,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IpcError {
    code: IpcErrorCode,
    message: String,
}

impl IpcError {
    #[must_use]
    pub fn new(code: IpcErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    #[must_use]
    pub const fn code(&self) -> IpcErrorCode {
        self.code
    }
}

#[derive(Debug)]
pub struct ProtocolNegotiation {
    version: u8,
}

impl ProtocolNegotiation {
    pub fn negotiate(client_min_version: u8, client_max_version: u8) -> Result<Self, IpcError> {
        let overlap_min = client_min_version.max(MINIMUM_PROTOCOL_VERSION);
        let overlap_max = client_max_version.min(CURRENT_PROTOCOL_VERSION);
        if overlap_min <= overlap_max {
            Ok(Self {
                version: overlap_max,
            })
        } else {
            Err(IpcError::new(
                IpcErrorCode::UnsupportedVersion,
                "client and service protocol versions do not overlap",
            ))
        }
    }

    #[must_use]
    pub const fn version(&self) -> u8 {
        self.version
    }
}

#[derive(Clone, Debug)]
pub struct ServiceState {
    generation: Option<SnapshotGeneration>,
    health: ServiceHealth,
    volumes: Vec<String>,
    volume_statuses: Vec<VolumeStatus>,
    documents: Vec<SearchDocument>,
    folder_roots: Vec<FolderRootStatus>,
}

impl ServiceState {
    #[must_use]
    pub fn ready(
        generation: SnapshotGeneration,
        volumes: Vec<String>,
        documents: Vec<SearchDocument>,
    ) -> Self {
        let volume_statuses = volumes
            .iter()
            .map(|root| VolumeStatus::fresh(root.clone()))
            .collect();
        Self::with_volume_statuses(
            Some(generation),
            ServiceHealth::Ready,
            volume_statuses,
            documents,
        )
    }

    #[must_use]
    pub fn with_volume_statuses(
        generation: Option<SnapshotGeneration>,
        health: ServiceHealth,
        volume_statuses: Vec<VolumeStatus>,
        documents: Vec<SearchDocument>,
    ) -> Self {
        let volumes = volume_statuses
            .iter()
            .map(|status| status.root.clone())
            .collect();
        Self {
            generation,
            health,
            volumes,
            volume_statuses,
            documents,
            folder_roots: Vec::new(),
        }
    }

    #[must_use]
    pub fn with_folder_roots(mut self, folder_roots: Vec<FolderRootStatus>) -> Self {
        self.folder_roots = folder_roots;
        self
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ServiceLimits {
    pub max_query_bytes: usize,
    pub max_page_limit: usize,
    pub max_concurrent_requests: usize,
}

impl Default for ServiceLimits {
    fn default() -> Self {
        Self {
            max_query_bytes: 4096,
            max_page_limit: 1000,
            max_concurrent_requests: 4,
        }
    }
}

/// Authorization policy governing who may request service shutdown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShutdownPolicy {
    /// Installed (SCM) mode: client must hold BUILTIN\Administrators membership.
    RequireAdministrators,
    /// Portable user-process mode: client SID must equal the service owner SID.
    ///
    /// # SID canonicalization invariant
    ///
    /// The stored owner SID, and every `client_sid` compared against it via
    /// [`ShutdownPolicy::authorizes`], must be the canonical string form
    /// produced by `ConvertSidToStringSidW` — the same form captured from
    /// the transport's impersonation of the connecting client and, later,
    /// returned by `current_process_user_sid`. Comparison is case-sensitive
    /// exact string equality with no normalization. Never populate this
    /// variant with a SID sourced from config files, CLI args, or
    /// environment variables unless it has first been round-tripped through
    /// that canonical `ConvertSidToStringSidW` form — an uncanonicalized
    /// owner SID will silently fail to match a legitimate owner and can
    /// either lock out the rightful owner or, if written carelessly,
    /// accidentally match an unintended client.
    RequireOwnerSid(String),
    /// Default until configured: every shutdown request is denied.
    Deny,
}

impl ShutdownPolicy {
    /// Returns whether `client_sid` (with `client_is_admin` membership, when
    /// relevant) is authorized to request shutdown under this policy.
    ///
    /// For [`ShutdownPolicy::RequireOwnerSid`], `client_sid` is compared to
    /// the stored owner SID using case-sensitive exact string equality; both
    /// values must already be in canonical `ConvertSidToStringSidW` form
    /// (see the invariant documented on that variant). This method performs
    /// no normalization of its own.
    #[must_use]
    pub fn authorizes(&self, client_sid: &str, client_is_admin: bool) -> bool {
        match self {
            Self::RequireAdministrators => client_is_admin,
            Self::RequireOwnerSid(owner) => client_sid == owner,
            Self::Deny => false,
        }
    }
}

pub struct ServiceCore {
    state: ServiceState,
    limits: ServiceLimits,
    generation: RefCell<Option<SnapshotGeneration>>,
    indexed_documents: RefCell<Vec<SearchDocument>>,
    query_engine: RefCell<Option<QueryEngine>>,
    cancellation_ids: RefCell<BTreeSet<String>>,
    folder_roots: RefCell<Vec<FolderRootStatus>>,
    folder_root_config: Option<RefCell<ServiceFolderRootConfig>>,
    diagnostic_root_registry: RefCell<DiagnosticRootRegistry>,
    diagnostic_root_registry_path: Option<PathBuf>,
    diagnostics_timeline: RefCell<HealthTimeline>,
    diagnostics_store_path: RefCell<Option<PathBuf>>,
    shutdown_policy: RefCell<ShutdownPolicy>,
    shutdown_requested: Cell<bool>,
}

struct ServiceFolderRootConfig {
    path: PathBuf,
    store: FolderRootConfigStore,
}

const DIAGNOSTIC_ROOT_REGISTRY_HEADER: &str = "FFINDER-DIAGNOSTIC-ROOT-REGISTRY\t1";

struct DiagnosticRootRegistry {
    roots: BTreeMap<String, DiagnosticRootId>,
    next_slot: u64,
}

impl DiagnosticRootRegistry {
    fn new() -> Self {
        Self {
            roots: BTreeMap::new(),
            next_slot: 1,
        }
    }

    fn for_root_ids<'a>(root_ids: impl Iterator<Item = &'a str>) -> Result<Self, String> {
        let mut registry = Self::new();
        for root_id in root_ids {
            registry.assign(root_id)?;
        }
        Ok(registry)
    }

    fn ensure_root_ids<'a>(
        &mut self,
        root_ids: impl Iterator<Item = &'a str>,
    ) -> Result<bool, IpcError> {
        let mut changed = false;
        for root_id in root_ids {
            let (_, assigned) = self
                .assign(root_id)
                .map_err(|message| IpcError::new(IpcErrorCode::MalformedMessage, message))?;
            changed |= assigned;
        }
        Ok(changed)
    }

    fn assign(&mut self, root_id: &str) -> Result<(DiagnosticRootId, bool), String> {
        if let Some(root_id) = self.roots.get(root_id) {
            return Ok((*root_id, false));
        }
        let slot = self.next_slot;
        self.next_slot = self
            .next_slot
            .checked_add(1)
            .ok_or_else(|| "diagnostic root registry exhausted numeric slots".to_owned())?;
        let diagnostic_root_id = DiagnosticRootId::assigned(slot);
        self.roots.insert(root_id.to_owned(), diagnostic_root_id);
        Ok((diagnostic_root_id, true))
    }

    fn get(&self, root_id: &str) -> Option<DiagnosticRootId> {
        self.roots.get(root_id).copied()
    }
}

impl ServiceCore {
    #[must_use]
    pub fn new(state: ServiceState) -> Self {
        Self::with_limits(state, ServiceLimits::default())
    }

    #[must_use]
    pub fn with_limits(state: ServiceState, limits: ServiceLimits) -> Self {
        let generation = state.generation;
        let indexed_documents = state.documents.clone();
        let diagnostic_root_registry = DiagnosticRootRegistry::for_root_ids(
            state.folder_roots.iter().map(|root| root.id.as_str()),
        )
        .expect("in-memory diagnostic root registry slots are available");
        let query_engine = state
            .generation
            .map(|generation| QueryEngine::build(generation, indexed_documents.clone()));
        Self {
            folder_roots: RefCell::new(state.folder_roots.clone()),
            state,
            limits,
            generation: RefCell::new(generation),
            indexed_documents: RefCell::new(indexed_documents),
            query_engine: RefCell::new(query_engine),
            cancellation_ids: RefCell::new(BTreeSet::new()),
            folder_root_config: None,
            diagnostic_root_registry: RefCell::new(diagnostic_root_registry),
            diagnostic_root_registry_path: None,
            diagnostics_timeline: RefCell::new(HealthTimeline::new()),
            diagnostics_store_path: RefCell::new(None),
            shutdown_policy: RefCell::new(ShutdownPolicy::Deny),
            shutdown_requested: Cell::new(false),
        }
    }

    pub fn with_folder_root_config_file(
        state: ServiceState,
        limits: ServiceLimits,
        config_path: impl Into<PathBuf>,
    ) -> Result<Self, IpcError> {
        let config_path = config_path.into();
        let store = read_folder_root_config_file(&config_path)?;
        let folder_roots = folder_root_statuses_from_config_store(&store);
        let diagnostic_root_registry_path = diagnostic_root_registry_path(&config_path);
        let mut diagnostic_root_registry =
            read_diagnostic_root_registry_file(&diagnostic_root_registry_path)
                .unwrap_or_else(|_| DiagnosticRootRegistry::new());
        if diagnostic_root_registry
            .ensure_root_ids(store.roots().iter().map(|root| root.id().as_str()))
            .unwrap_or(false)
        {
            let _ = write_diagnostic_root_registry_file(
                &diagnostic_root_registry_path,
                &diagnostic_root_registry,
            );
        }
        let generation = state.generation;
        let indexed_documents = state.documents.clone();
        let query_engine = state
            .generation
            .map(|generation| QueryEngine::build(generation, indexed_documents.clone()));
        Ok(Self {
            state,
            limits,
            generation: RefCell::new(generation),
            indexed_documents: RefCell::new(indexed_documents),
            query_engine: RefCell::new(query_engine),
            cancellation_ids: RefCell::new(BTreeSet::new()),
            folder_roots: RefCell::new(folder_roots),
            folder_root_config: Some(RefCell::new(ServiceFolderRootConfig {
                path: config_path,
                store,
            })),
            diagnostic_root_registry: RefCell::new(diagnostic_root_registry),
            diagnostic_root_registry_path: Some(diagnostic_root_registry_path),
            diagnostics_timeline: RefCell::new(HealthTimeline::new()),
            diagnostics_store_path: RefCell::new(None),
            shutdown_policy: RefCell::new(ShutdownPolicy::Deny),
            shutdown_requested: Cell::new(false),
        })
    }

    /// Configure the authorization policy for `IpcRequest::Shutdown`.
    ///
    /// Defaults to [`ShutdownPolicy::Deny`] until set explicitly.
    pub fn set_shutdown_policy(&self, policy: ShutdownPolicy) {
        *self.shutdown_policy.borrow_mut() = policy;
    }

    /// Whether an authorized shutdown request has been accepted.
    #[must_use]
    pub fn shutdown_requested(&self) -> bool {
        self.shutdown_requested.get()
    }

    #[must_use]
    pub fn diagnostics_timeline(&self) -> HealthTimeline {
        self.diagnostics_timeline.borrow().clone()
    }

    /// Seeds diagnostics recovered by the service host and persistently records
    /// subsequent diagnostic updates. Store failures are intentionally ignored:
    /// diagnostics must never alter indexing, watcher, or lifecycle behavior.
    pub fn enable_persisted_diagnostics(
        &self,
        timeline: HealthTimeline,
        store_path: impl Into<PathBuf>,
    ) {
        *self.diagnostics_timeline.borrow_mut() = timeline;
        *self.diagnostics_store_path.borrow_mut() = Some(store_path.into());
    }

    pub fn record_service_started(&self, timestamp_ms: u64) {
        self.update_diagnostics(|timeline| {
            timeline.record(DiagnosticEvent::service_started(timestamp_ms));
        });
    }

    pub fn record_service_stopped(&self, timestamp_ms: u64) {
        self.update_diagnostics(|timeline| {
            timeline.record(DiagnosticEvent::service_stopped(timestamp_ms));
        });
    }

    pub fn record_watcher_failure(
        &self,
        root_id: &str,
        reason: DiagnosticReason,
        timestamp_ms: u64,
    ) {
        if reason != DiagnosticReason::WatcherUnavailable {
            return;
        }
        if let Some(diagnostic_root_id) = self.diagnostic_root_id(root_id) {
            self.update_diagnostics(|timeline| {
                timeline.record(DiagnosticEvent::watcher_failed(
                    diagnostic_root_id,
                    timestamp_ms,
                ));
            });
        }
    }

    pub fn handle_request(&self, identity: ClientIdentity, request: IpcRequest) -> IpcResponse {
        self.handle_request_for_client(identity.sid(), false, request)
    }

    /// Dispatch a request on behalf of a client, given its SID and whether
    /// the transport has established that the client holds
    /// BUILTIN\Administrators membership.
    ///
    /// `handle_request` delegates here with `client_is_admin = false`; the
    /// real admin-membership check is wired by the transport layer (see
    /// Task 2.4).
    pub fn handle_request_for_client(
        &self,
        client_sid: &str,
        client_is_admin: bool,
        request: IpcRequest,
    ) -> IpcResponse {
        let identity = ClientIdentity::local_user(client_sid.to_owned());
        match request {
            IpcRequest::Negotiate {
                client_min_version,
                client_max_version,
            } => match ProtocolNegotiation::negotiate(client_min_version, client_max_version) {
                Ok(negotiated) => IpcResponse::Negotiated {
                    version: negotiated.version(),
                },
                Err(error) => error_response(error),
            },
            IpcRequest::Status => IpcResponse::Status(StatusResponse {
                health: self.state.health,
                generation: *self.generation.borrow(),
                volumes: self.state.volumes.clone(),
                volume_statuses: self.state.volume_statuses.clone(),
                client_sid: identity.sid().to_owned(),
            }),
            IpcRequest::Search(request) => self.handle_search(request),
            IpcRequest::Cancel(request) => self.handle_cancel(request),
            IpcRequest::Rebuild(request) => self.handle_rebuild(request),
            IpcRequest::FolderRoots => IpcResponse::FolderRoots {
                roots: self.folder_roots.borrow().clone(),
            },
            IpcRequest::FolderRootAdd { id, path } => self.handle_folder_root_add(id, path),
            IpcRequest::FolderRootRemove { id } => self.handle_folder_root_remove(id),
            IpcRequest::FolderRootRebuild { id, force } => {
                self.handle_folder_root_rebuild(id, force)
            }
            IpcRequest::FolderRootWatchEvent { id, kind, path } => {
                self.handle_folder_root_watch_event(id, kind, path)
            }
            IpcRequest::FolderRootReconcile { id, force } => {
                self.handle_folder_root_reconcile(id, force)
            }
            IpcRequest::DiagnosticsTimeline => IpcResponse::DiagnosticsTimeline {
                timeline: self.diagnostics_timeline(),
            },
            IpcRequest::PortableChildRestarted => {
                self.update_diagnostics(|timeline| {
                    timeline.record(DiagnosticEvent::portable_child_restarted(
                        current_timestamp_ms(),
                    ));
                });
                IpcResponse::PortableChildRestartedAccepted
            }
            IpcRequest::Shutdown => {
                if self
                    .shutdown_policy
                    .borrow()
                    .authorizes(client_sid, client_is_admin)
                {
                    self.shutdown_requested.set(true);
                    IpcResponse::ShutdownAccepted
                } else {
                    self.update_diagnostics(|timeline| {
                        timeline.record(DiagnosticEvent::ipc_denied(current_timestamp_ms()));
                    });
                    IpcResponse::Error {
                        code: IpcErrorCode::PermissionDenied,
                        message: "shutdown requires authorization".to_owned(),
                    }
                }
            }
        }
    }

    fn handle_search(&self, request: SearchRequest) -> IpcResponse {
        if request.query.len() > self.limits.max_query_bytes {
            return IpcResponse::Error {
                code: IpcErrorCode::RequestTooLarge,
                message: "query exceeds maximum request size".to_owned(),
            };
        }
        if request.page.limit > self.limits.max_page_limit {
            return IpcResponse::Error {
                code: IpcErrorCode::PageLimitExceeded,
                message: "page limit exceeds service limit".to_owned(),
            };
        }
        if let Some(cancellation_id) = &request.cancellation_id {
            self.cancellation_ids
                .borrow_mut()
                .insert(cancellation_id.clone());
        }
        let query_engine = self.query_engine.borrow();
        let Some(engine) = query_engine.as_ref() else {
            return IpcResponse::Error {
                code: IpcErrorCode::InvalidQuery,
                message: "search is unavailable until an index generation is ready".to_owned(),
            };
        };
        let query = match parse_query(&request.query) {
            Ok(query) => query,
            Err(diagnostic) => {
                return IpcResponse::Error {
                    code: IpcErrorCode::InvalidQuery,
                    message: format!("invalid query: {:?}", diagnostic.kind()),
                };
            }
        };
        match evaluate_query(
            engine,
            &query,
            PageRequest::new(request.page.offset, request.page.limit),
            &CancellationToken::new(),
        ) {
            Ok(page) => IpcResponse::Search {
                generation: page.generation(),
                rows: page.rows().to_vec(),
                next_offset: page.next_offset(),
            },
            Err(_) => IpcResponse::Error {
                code: IpcErrorCode::SearchCancelled,
                message: "search was cancelled".to_owned(),
            },
        }
    }

    fn handle_cancel(&self, request: CancelRequest) -> IpcResponse {
        if self
            .cancellation_ids
            .borrow_mut()
            .remove(&request.cancellation_id)
        {
            IpcResponse::Cancelled
        } else {
            IpcResponse::Error {
                code: IpcErrorCode::CancellationNotFound,
                message: "cancellation id is not registered".to_owned(),
            }
        }
    }

    fn handle_rebuild(&self, request: RebuildRequest) -> IpcResponse {
        if !request.force {
            return IpcResponse::Error {
                code: IpcErrorCode::PermissionDenied,
                message: "rebuild requires explicit force confirmation".to_owned(),
            };
        }

        IpcResponse::RebuildAccepted {
            target: request.target,
        }
    }

    fn handle_folder_root_add(&self, id: String, path: String) -> IpcResponse {
        if let Some(config) = &self.folder_root_config {
            return self.handle_persisted_folder_root_add(config, id, path);
        }

        let mut folder_roots = self.folder_roots.borrow_mut();
        if folder_roots.iter().any(|root| root.id == id) {
            return IpcResponse::Error {
                code: IpcErrorCode::AlreadyExists,
                message: "folder root id already exists".to_owned(),
            };
        }

        let root = FolderRootStatus::stale(id, path, "configured; scan required");
        folder_roots.push(root.clone());
        let _ = self.ensure_diagnostic_root_id(&root.id);
        IpcResponse::FolderRootChanged { root }
    }

    fn handle_folder_root_remove(&self, id: String) -> IpcResponse {
        if let Some(config) = &self.folder_root_config {
            return self.handle_persisted_folder_root_remove(config, id);
        }

        let mut folder_roots = self.folder_roots.borrow_mut();
        let Some(index) = folder_roots.iter().position(|root| root.id == id) else {
            return IpcResponse::Error {
                code: IpcErrorCode::NotFound,
                message: "folder root id was not found".to_owned(),
            };
        };

        folder_roots.remove(index);
        drop(folder_roots);
        self.remove_folder_root_documents(&id);
        self.clear_successful_reconcile(&id);
        IpcResponse::FolderRootRemoved { id }
    }

    fn handle_persisted_folder_root_add(
        &self,
        config: &RefCell<ServiceFolderRootConfig>,
        id: String,
        path: String,
    ) -> IpcResponse {
        let root_id = match FolderRootId::new(id.clone()) {
            Ok(root_id) => root_id,
            Err(_) => {
                return IpcResponse::Error {
                    code: IpcErrorCode::InvalidQuery,
                    message: "invalid folder root id".to_owned(),
                };
            }
        };
        let root = FolderRootConfig::new(root_id, PathBuf::from(path.clone()));
        let mut config = config.borrow_mut();
        match config.store.add(root) {
            Ok(()) => {}
            Err(FolderConfigStoreError::DuplicateRootId) => {
                return IpcResponse::Error {
                    code: IpcErrorCode::AlreadyExists,
                    message: "folder root id already exists".to_owned(),
                };
            }
            Err(error) => {
                return IpcResponse::Error {
                    code: IpcErrorCode::InvalidQuery,
                    message: format!("invalid folder root config: {error}"),
                };
            }
        }

        if let Err(error) = write_folder_root_config_file(&config.path, &config.store) {
            return IpcResponse::Error {
                code: IpcErrorCode::PermissionDenied,
                message: format!("folder root config write failed: {error}"),
            };
        }
        drop(config);

        let root = FolderRootStatus::stale(id, path, "configured; scan required");
        self.folder_roots.borrow_mut().push(root.clone());
        let _ = self.ensure_diagnostic_root_id(&root.id);
        IpcResponse::FolderRootChanged { root }
    }

    fn handle_persisted_folder_root_remove(
        &self,
        config: &RefCell<ServiceFolderRootConfig>,
        id: String,
    ) -> IpcResponse {
        let root_id = match FolderRootId::new(id.clone()) {
            Ok(root_id) => root_id,
            Err(_) => {
                return IpcResponse::Error {
                    code: IpcErrorCode::InvalidQuery,
                    message: "invalid folder root id".to_owned(),
                };
            }
        };
        let mut config = config.borrow_mut();
        if !config.store.remove(&root_id) {
            return IpcResponse::Error {
                code: IpcErrorCode::NotFound,
                message: "folder root id was not found".to_owned(),
            };
        }
        if let Err(error) = write_folder_root_config_file(&config.path, &config.store) {
            return IpcResponse::Error {
                code: IpcErrorCode::PermissionDenied,
                message: format!("folder root config write failed: {error}"),
            };
        }
        drop(config);
        self.folder_roots.borrow_mut().retain(|root| root.id != id);
        self.remove_folder_root_documents(&id);
        self.clear_successful_reconcile(&id);
        IpcResponse::FolderRootRemoved { id }
    }

    fn handle_folder_root_rebuild(&self, id: String, force: bool) -> IpcResponse {
        if !force {
            return IpcResponse::Error {
                code: IpcErrorCode::PermissionDenied,
                message: "folder root rebuild requires explicit force confirmation".to_owned(),
            };
        }
        match self.scan_folder_root_into_index(
            &id,
            "recursive scan completed; stale until reconciliation",
            "recursive scan limit reached; stale until reconciliation",
        ) {
            Ok((root, generation, indexed_entries)) => IpcResponse::FolderRootRebuilt {
                root,
                generation,
                indexed_entries,
            },
            Err(response) => response,
        }
    }

    fn handle_folder_root_watch_event(
        &self,
        id: String,
        kind: FolderRootWatchEventKind,
        _path: String,
    ) -> IpcResponse {
        let Some(config) = self.folder_root_config_for_id(&id) else {
            return IpcResponse::Error {
                code: IpcErrorCode::NotFound,
                message: "folder root id was not found".to_owned(),
            };
        };
        let path = config.root_path().to_string_lossy().to_string();
        let root = match kind {
            FolderRootWatchEventKind::Offline => {
                FolderRootStatus::offline(id, path, "watcher reported folder root unavailable")
            }
            FolderRootWatchEventKind::Overflow => {
                FolderRootStatus::stale(id, path, "watcher overflow; reconciliation required")
            }
            FolderRootWatchEventKind::Online => FolderRootStatus::stale(
                id,
                path,
                "watcher reported root online; reconciliation required",
            ),
            FolderRootWatchEventKind::Created
            | FolderRootWatchEventKind::Modified
            | FolderRootWatchEventKind::Removed
            | FolderRootWatchEventKind::Renamed => {
                FolderRootStatus::stale(id, path, "watch event observed; reconciliation required")
            }
        };
        self.replace_folder_root_status(root.clone());
        IpcResponse::FolderRootChanged { root }
    }

    fn handle_folder_root_reconcile(&self, id: String, force: bool) -> IpcResponse {
        if !force {
            return IpcResponse::Error {
                code: IpcErrorCode::PermissionDenied,
                message: "folder root reconciliation requires explicit force confirmation"
                    .to_owned(),
            };
        }
        match self.scan_folder_root_into_index(
            &id,
            "reconciliation completed; stale until watcher baseline is active",
            "reconciliation limit reached; stale until watcher baseline is active",
        ) {
            Ok((root, generation, indexed_entries)) => {
                self.record_reconciliation_succeeded(&id, current_timestamp_ms());
                IpcResponse::FolderRootReconciled {
                    root,
                    generation,
                    indexed_entries,
                }
            }
            Err(response) => {
                self.record_reconciliation_failed(&id, current_timestamp_ms());
                response
            }
        }
    }

    fn scan_folder_root_into_index(
        &self,
        id: &str,
        completed_detail: &'static str,
        limit_detail: &'static str,
    ) -> Result<(FolderRootStatus, SnapshotGeneration, usize), IpcResponse> {
        let Some(config) = self.folder_root_config_for_id(id) else {
            return Err(IpcResponse::Error {
                code: IpcErrorCode::NotFound,
                message: "folder root id was not found".to_owned(),
            });
        };
        let report = match scan_folder_root(
            &config,
            &FolderScanOptions::default(),
            &FolderScanCancellation::new(),
        ) {
            Ok(report) => report,
            Err(error) => {
                return Err(IpcResponse::Error {
                    code: IpcErrorCode::PermissionDenied,
                    message: format!("folder root scan failed: {error}"),
                });
            }
        };
        let indexed_entries = report.documents.len();
        let root = folder_root_status_from_scan_report(&report, completed_detail, limit_detail);
        self.replace_folder_root_status(root.clone());
        self.replace_folder_root_documents(id, report.documents);
        let generation = self.next_generation();
        self.rebuild_query_engine(generation);
        Ok((root, generation, indexed_entries))
    }

    /// Configured root paths by id, for callers that must validate watcher
    /// event paths against the root they claim to belong to.
    #[must_use]
    pub fn folder_root_paths(&self) -> BTreeMap<String, PathBuf> {
        if let Some(config) = &self.folder_root_config {
            let config = config.borrow();
            return config
                .store
                .roots()
                .iter()
                .map(|root| {
                    (
                        root.id().as_str().to_owned(),
                        root.root_path().to_path_buf(),
                    )
                })
                .collect();
        }

        self.folder_roots
            .borrow()
            .iter()
            .map(|root| (root.id.clone(), PathBuf::from(root.path.clone())))
            .collect()
    }

    fn folder_root_config_for_id(&self, id: &str) -> Option<FolderRootConfig> {
        if let Some(config) = &self.folder_root_config {
            let config = config.borrow();
            return config
                .store
                .roots()
                .iter()
                .find(|root| root.id().as_str() == id)
                .cloned();
        }

        self.folder_roots
            .borrow()
            .iter()
            .find(|root| root.id == id)
            .and_then(|root| {
                FolderRootId::new(root.id.clone())
                    .ok()
                    .map(|root_id| FolderRootConfig::new(root_id, PathBuf::from(root.path.clone())))
            })
    }

    fn replace_folder_root_status(&self, root: FolderRootStatus) {
        let mut roots = self.folder_roots.borrow_mut();
        if let Some(existing) = roots.iter_mut().find(|existing| existing.id == root.id) {
            *existing = root;
        } else {
            roots.push(root);
        }
    }

    fn ensure_diagnostic_root_id(&self, root_id: &str) -> Option<DiagnosticRootId> {
        let mut registry = self.diagnostic_root_registry.borrow_mut();
        let (diagnostic_root_id, created) = registry.assign(root_id).ok()?;
        if created {
            if let Some(path) = &self.diagnostic_root_registry_path {
                let _ = write_diagnostic_root_registry_file(path, &registry);
            }
        }
        Some(diagnostic_root_id)
    }

    fn diagnostic_root_id(&self, root_id: &str) -> Option<DiagnosticRootId> {
        self.diagnostic_root_registry.borrow().get(root_id)
    }

    fn record_reconciliation_succeeded(&self, root_id: &str, timestamp_ms: u64) {
        if let Some(diagnostic_root_id) = self.diagnostic_root_id(root_id) {
            self.update_diagnostics(|timeline| {
                timeline.mark_reconcile_succeeded(diagnostic_root_id, timestamp_ms);
            });
        }
    }

    fn record_reconciliation_failed(&self, root_id: &str, timestamp_ms: u64) {
        if let Some(diagnostic_root_id) = self.diagnostic_root_id(root_id) {
            self.update_diagnostics(|timeline| {
                timeline.record(DiagnosticEvent::reconciliation_failed(
                    diagnostic_root_id,
                    timestamp_ms,
                ));
            });
        }
    }

    fn clear_successful_reconcile(&self, root_id: &str) {
        if let Some(diagnostic_root_id) = self.diagnostic_root_id(root_id) {
            self.update_diagnostics(|timeline| {
                timeline.clear_successful_reconcile(&diagnostic_root_id);
            });
        }
    }

    fn update_diagnostics(&self, update: impl FnOnce(&mut HealthTimeline)) {
        {
            let mut timeline = self.diagnostics_timeline.borrow_mut();
            update(&mut timeline);
        }
        self.persist_diagnostics_best_effort();
    }

    fn persist_diagnostics_best_effort(&self) {
        let Some(path) = self.diagnostics_store_path.borrow().clone() else {
            return;
        };
        let timeline = self.diagnostics_timeline();
        let _ = HealthTimelineStore::save_atomic(path, &timeline);
    }

    fn replace_folder_root_documents(&self, id: &str, documents: Vec<SearchDocument>) {
        let mut indexed_documents = self.indexed_documents.borrow_mut();
        indexed_documents.retain(|document| !document_is_from_folder_root(document, id));
        indexed_documents.extend(documents);
    }

    fn remove_folder_root_documents(&self, id: &str) {
        let mut indexed_documents = self.indexed_documents.borrow_mut();
        let original_len = indexed_documents.len();
        indexed_documents.retain(|document| !document_is_from_folder_root(document, id));
        if indexed_documents.len() != original_len {
            let generation = self.next_generation();
            drop(indexed_documents);
            self.rebuild_query_engine(generation);
        }
    }

    fn next_generation(&self) -> SnapshotGeneration {
        let mut generation = self.generation.borrow_mut();
        let next = generation
            .map(|generation| generation.get().saturating_add(1))
            .unwrap_or(1);
        let next = SnapshotGeneration::new(next);
        *generation = Some(next);
        next
    }

    fn rebuild_query_engine(&self, generation: SnapshotGeneration) {
        *self.query_engine.borrow_mut() = Some(QueryEngine::build(
            generation,
            self.indexed_documents.borrow().clone(),
        ));
    }
}

fn document_is_from_folder_root(document: &SearchDocument, id: &str) -> bool {
    matches!(
        document.source(),
        SearchResultSource::FolderRoot { id: source_id } if source_id == id
    )
}

fn folder_root_status_from_scan_report(
    report: &ffinder_folder_index::FolderScanReport,
    completed_detail: &'static str,
    limit_detail: &'static str,
) -> FolderRootStatus {
    let path = report.root_path.to_string_lossy().to_string();
    match report.state {
        ScannedFolderRootState::Offline => FolderRootStatus::offline(
            report.root_id.as_str(),
            path,
            report
                .offline_reason
                .as_deref()
                .unwrap_or("folder root is not available"),
        ),
        ScannedFolderRootState::Fresh | ScannedFolderRootState::Stale => {
            let detail = if report.limit_reached {
                limit_detail
            } else {
                completed_detail
            };
            FolderRootStatus::stale(report.root_id.as_str(), path, detail)
        }
    }
}

fn read_folder_root_config_file(path: &Path) -> Result<FolderRootConfigStore, IpcError> {
    match fs::read_to_string(path) {
        Ok(text) => FolderRootConfigStore::from_text(&text).map_err(|error| {
            IpcError::new(
                IpcErrorCode::MalformedMessage,
                format!("folder root config parse failed: {error}"),
            )
        }),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(FolderRootConfigStore::new()),
        Err(error) => Err(IpcError::new(
            IpcErrorCode::PermissionDenied,
            format!("folder root config read failed: {error}"),
        )),
    }
}

fn write_folder_root_config_file(path: &Path, store: &FolderRootConfigStore) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, store.to_text())
}

fn diagnostic_root_registry_path(config_path: &Path) -> PathBuf {
    config_path.with_extension("diagnostic-roots")
}

fn read_diagnostic_root_registry_file(path: &Path) -> Result<DiagnosticRootRegistry, IpcError> {
    remove_stale_diagnostic_root_registry_temporaries(path)?;
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(DiagnosticRootRegistry {
                roots: BTreeMap::new(),
                next_slot: 1,
            });
        }
        Err(error) => {
            return Err(IpcError::new(
                IpcErrorCode::PermissionDenied,
                format!("diagnostic root registry read failed: {error}"),
            ));
        }
    };
    if text.contains('\r') || !text.ends_with('\n') {
        return Err(IpcError::new(
            IpcErrorCode::MalformedMessage,
            "invalid diagnostic root registry format",
        ));
    }
    let mut lines = text.lines();
    if lines.next() != Some(DIAGNOSTIC_ROOT_REGISTRY_HEADER) {
        return Err(IpcError::new(
            IpcErrorCode::MalformedMessage,
            "unsupported diagnostic root registry format",
        ));
    }
    let Some(next_line) = lines.next() else {
        return Err(IpcError::new(
            IpcErrorCode::MalformedMessage,
            "missing diagnostic root registry next slot",
        ));
    };
    let Some(next_slot) = next_line.strip_prefix("next\t") else {
        return Err(IpcError::new(
            IpcErrorCode::MalformedMessage,
            "invalid diagnostic root registry next slot",
        ));
    };
    let next_slot = next_slot.parse::<u64>().map_err(|_| {
        IpcError::new(
            IpcErrorCode::MalformedMessage,
            "invalid diagnostic root registry next slot",
        )
    })?;
    if next_slot == 0 {
        return Err(IpcError::new(
            IpcErrorCode::MalformedMessage,
            "invalid diagnostic root registry next slot",
        ));
    }
    let mut roots = BTreeMap::new();
    let mut seen_slots = BTreeSet::new();
    for line in lines {
        let Some(record) = line.strip_prefix("root\t") else {
            return Err(IpcError::new(
                IpcErrorCode::MalformedMessage,
                "invalid diagnostic root registry record",
            ));
        };
        let Some((slot, root_id)) = record.split_once('\t') else {
            return Err(IpcError::new(
                IpcErrorCode::MalformedMessage,
                "invalid diagnostic root registry record",
            ));
        };
        let slot = slot.parse::<u64>().map_err(|_| {
            IpcError::new(
                IpcErrorCode::MalformedMessage,
                "invalid diagnostic root registry slot",
            )
        })?;
        if slot == 0 || slot >= next_slot || !seen_slots.insert(slot) {
            return Err(IpcError::new(
                IpcErrorCode::MalformedMessage,
                "invalid diagnostic root registry slot",
            ));
        }
        let root_id = decode_registry_root_id(root_id).ok_or_else(|| {
            IpcError::new(
                IpcErrorCode::MalformedMessage,
                "invalid diagnostic root registry identifier",
            )
        })?;
        if roots
            .insert(root_id, DiagnosticRootId::assigned(slot))
            .is_some()
        {
            return Err(IpcError::new(
                IpcErrorCode::MalformedMessage,
                "duplicate diagnostic root registry identifier",
            ));
        }
    }
    Ok(DiagnosticRootRegistry { roots, next_slot })
}

fn write_diagnostic_root_registry_file(
    path: &Path,
    registry: &DiagnosticRootRegistry,
) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut text = format!(
        "{DIAGNOSTIC_ROOT_REGISTRY_HEADER}\nnext\t{}\n",
        registry.next_slot
    );
    for (root_id, diagnostic_root_id) in &registry.roots {
        text.push_str("root\t");
        text.push_str(&diagnostic_root_id.slot().to_string());
        text.push('\t');
        text.push_str(&encode_registry_root_id(root_id));
        text.push('\n');
    }
    let temporary = diagnostic_root_registry_temporary_path(path)?;
    let write_result = (|| -> io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()
    })();
    if let Err(error) = write_result {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    if let Err(error) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    Ok(())
}

fn diagnostic_root_registry_temporary_path(path: &Path) -> io::Result<PathBuf> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid registry path"))?;
    for attempt in 0..128 {
        let temporary = parent.join(format!(
            ".{file_name}.{}.{}.tmp",
            std::process::id(),
            attempt
        ));
        if !temporary.exists() {
            return Ok(temporary);
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "unable to allocate diagnostic root registry temporary file",
    ))
}

fn remove_stale_diagnostic_root_registry_temporaries(path: &Path) -> Result<(), IpcError> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| {
            IpcError::new(
                IpcErrorCode::MalformedMessage,
                "invalid diagnostic root registry path",
            )
        })?;
    let prefix = format!(".{file_name}.");
    let entries = match fs::read_dir(parent) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(IpcError::new(
                IpcErrorCode::PermissionDenied,
                format!("diagnostic root registry recovery failed: {error}"),
            ));
        }
    };
    for entry in entries {
        let entry = entry.map_err(|error| {
            IpcError::new(
                IpcErrorCode::PermissionDenied,
                format!("diagnostic root registry recovery failed: {error}"),
            )
        })?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if name.starts_with(&prefix) && name.ends_with(".tmp") {
            fs::remove_file(entry.path()).map_err(|error| {
                IpcError::new(
                    IpcErrorCode::PermissionDenied,
                    format!("diagnostic root registry recovery failed: {error}"),
                )
            })?;
        }
    }
    Ok(())
}

fn encode_registry_root_id(root_id: &str) -> String {
    root_id
        .as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn decode_registry_root_id(encoded: &str) -> Option<String> {
    if encoded.is_empty() || encoded.len() % 2 != 0 {
        return None;
    }
    let bytes = encoded
        .as_bytes()
        .chunks_exact(2)
        .map(|chunk| {
            std::str::from_utf8(chunk)
                .ok()
                .and_then(|chunk| u8::from_str_radix(chunk, 16).ok())
        })
        .collect::<Option<Vec<_>>>()?;
    String::from_utf8(bytes).ok()
}

fn current_timestamp_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis().try_into().unwrap_or(u64::MAX))
        .unwrap_or(0)
}

fn folder_root_statuses_from_config_store(store: &FolderRootConfigStore) -> Vec<FolderRootStatus> {
    store
        .roots()
        .iter()
        .map(|root| {
            FolderRootStatus::stale(
                root.id().as_str(),
                root.root_path().to_string_lossy(),
                "configured; scan required",
            )
        })
        .collect()
}

fn error_response(error: IpcError) -> IpcResponse {
    IpcResponse::Error {
        code: error.code,
        message: error.message,
    }
}

fn encode_payload(output: &mut Vec<u8>, payload: &IpcPayload) {
    match payload {
        IpcPayload::Request(IpcRequest::Negotiate {
            client_min_version,
            client_max_version,
        }) => {
            output.push(1);
            output.push(*client_min_version);
            output.push(*client_max_version);
        }
        IpcPayload::Request(IpcRequest::Status) => output.push(2),
        IpcPayload::Request(IpcRequest::Search(request)) => {
            output.push(3);
            write_string(output, &request.query);
            write_u64(output, request.page.offset as u64);
            write_u64(output, request.page.limit as u64);
            write_optional_string(output, request.cancellation_id.as_deref());
        }
        IpcPayload::Request(IpcRequest::Cancel(request)) => {
            output.push(4);
            write_string(output, &request.cancellation_id);
        }
        IpcPayload::Request(IpcRequest::Rebuild(request)) => {
            output.push(5);
            write_string(output, &request.target);
            output.push(u8::from(request.force));
        }
        IpcPayload::Request(IpcRequest::FolderRoots) => output.push(6),
        IpcPayload::Request(IpcRequest::FolderRootAdd { id, path }) => {
            output.push(7);
            write_string(output, id);
            write_string(output, path);
        }
        IpcPayload::Request(IpcRequest::FolderRootRemove { id }) => {
            output.push(8);
            write_string(output, id);
        }
        IpcPayload::Request(IpcRequest::FolderRootRebuild { id, force }) => {
            output.push(9);
            write_string(output, id);
            output.push(u8::from(*force));
        }
        IpcPayload::Request(IpcRequest::FolderRootWatchEvent { id, kind, path }) => {
            output.push(10);
            write_string(output, id);
            output.push(encode_folder_root_watch_event_kind(*kind));
            write_string(output, path);
        }
        IpcPayload::Request(IpcRequest::FolderRootReconcile { id, force }) => {
            output.push(11);
            write_string(output, id);
            output.push(u8::from(*force));
        }
        IpcPayload::Request(IpcRequest::Shutdown) => output.push(12),
        IpcPayload::Request(IpcRequest::DiagnosticsTimeline) => output.push(13),
        IpcPayload::Request(IpcRequest::PortableChildRestarted) => output.push(14),
        IpcPayload::Response(IpcResponse::Negotiated { version }) => {
            output.push(101);
            output.push(*version);
        }
        IpcPayload::Response(IpcResponse::Status(response)) => {
            output.push(102);
            output.push(encode_health(response.health));
            write_optional_generation(output, response.generation);
            write_string_vec(output, &response.volumes);
            write_volume_status_vec(output, &response.volume_statuses);
            write_string(output, &response.client_sid);
        }
        IpcPayload::Response(IpcResponse::Search {
            generation,
            rows,
            next_offset,
        }) => {
            output.push(103);
            write_u64(output, generation.get());
            write_u64(output, rows.len() as u64);
            for row in rows {
                write_u64(output, row.item_id().get());
                write_string(output, row.path());
                write_search_result_source(output, row.source());
            }
            match next_offset {
                Some(offset) => {
                    output.push(1);
                    write_u64(output, *offset as u64);
                }
                None => output.push(0),
            }
        }
        IpcPayload::Response(IpcResponse::Cancelled) => output.push(104),
        IpcPayload::Response(IpcResponse::Error { code, message }) => {
            output.push(105);
            output.push(encode_error_code(*code));
            write_string(output, message);
        }
        IpcPayload::Response(IpcResponse::RebuildAccepted { target }) => {
            output.push(106);
            write_string(output, target);
        }
        IpcPayload::Response(IpcResponse::FolderRoots { roots }) => {
            output.push(107);
            write_folder_root_status_vec(output, roots);
        }
        IpcPayload::Response(IpcResponse::FolderRootChanged { root }) => {
            output.push(108);
            write_folder_root_status(output, root);
        }
        IpcPayload::Response(IpcResponse::FolderRootRemoved { id }) => {
            output.push(109);
            write_string(output, id);
        }
        IpcPayload::Response(IpcResponse::FolderRootRebuilt {
            root,
            generation,
            indexed_entries,
        }) => {
            output.push(110);
            write_folder_root_status(output, root);
            write_u64(output, generation.get());
            write_u64(output, *indexed_entries as u64);
        }
        IpcPayload::Response(IpcResponse::FolderRootReconciled {
            root,
            generation,
            indexed_entries,
        }) => {
            output.push(111);
            write_folder_root_status(output, root);
            write_u64(output, generation.get());
            write_u64(output, *indexed_entries as u64);
        }
        IpcPayload::Response(IpcResponse::DiagnosticsTimeline { timeline }) => {
            output.push(113);
            write_health_timeline(output, timeline);
        }
        IpcPayload::Response(IpcResponse::PortableChildRestartedAccepted) => output.push(114),
        IpcPayload::Response(IpcResponse::ShutdownAccepted) => output.push(112),
    }
}

fn decode_payload(cursor: &mut ByteCursor<'_>) -> Result<IpcPayload, IpcError> {
    match cursor.read_u8()? {
        1 => Ok(IpcPayload::Request(IpcRequest::Negotiate {
            client_min_version: cursor.read_u8()?,
            client_max_version: cursor.read_u8()?,
        })),
        2 => Ok(IpcPayload::Request(IpcRequest::Status)),
        3 => Ok(IpcPayload::Request(IpcRequest::Search(SearchRequest {
            query: cursor.read_string()?,
            page: PageSpec {
                offset: cursor.read_usize()?,
                limit: cursor.read_usize()?,
            },
            cancellation_id: cursor.read_optional_string()?,
        }))),
        4 => Ok(IpcPayload::Request(IpcRequest::Cancel(CancelRequest {
            cancellation_id: cursor.read_string()?,
        }))),
        5 => Ok(IpcPayload::Request(IpcRequest::Rebuild(RebuildRequest {
            target: cursor.read_string()?,
            force: decode_bool(cursor.read_u8()?)?,
        }))),
        6 => Ok(IpcPayload::Request(IpcRequest::FolderRoots)),
        7 => Ok(IpcPayload::Request(IpcRequest::FolderRootAdd {
            id: cursor.read_string()?,
            path: cursor.read_string()?,
        })),
        8 => Ok(IpcPayload::Request(IpcRequest::FolderRootRemove {
            id: cursor.read_string()?,
        })),
        9 => Ok(IpcPayload::Request(IpcRequest::FolderRootRebuild {
            id: cursor.read_string()?,
            force: decode_bool(cursor.read_u8()?)?,
        })),
        10 => Ok(IpcPayload::Request(IpcRequest::FolderRootWatchEvent {
            id: cursor.read_string()?,
            kind: decode_folder_root_watch_event_kind(cursor.read_u8()?)?,
            path: cursor.read_string()?,
        })),
        11 => Ok(IpcPayload::Request(IpcRequest::FolderRootReconcile {
            id: cursor.read_string()?,
            force: decode_bool(cursor.read_u8()?)?,
        })),
        12 => Ok(IpcPayload::Request(IpcRequest::Shutdown)),
        13 => Ok(IpcPayload::Request(IpcRequest::DiagnosticsTimeline)),
        14 => Ok(IpcPayload::Request(IpcRequest::PortableChildRestarted)),
        101 => Ok(IpcPayload::Response(IpcResponse::Negotiated {
            version: cursor.read_u8()?,
        })),
        102 => Ok(IpcPayload::Response(IpcResponse::Status(StatusResponse {
            health: decode_health(cursor.read_u8()?)?,
            generation: cursor.read_optional_generation()?,
            volumes: cursor.read_string_vec()?,
            volume_statuses: cursor.read_volume_status_vec()?,
            client_sid: cursor.read_string()?,
        }))),
        103 => {
            let generation = SnapshotGeneration::new(cursor.read_u64()?);
            let row_count = cursor.read_u64()? as usize;
            let mut rows = Vec::with_capacity(row_count);
            for _ in 0..row_count {
                let item_id = ItemId::new(cursor.read_u64()?);
                let path = cursor.read_string()?;
                let source = cursor.read_search_result_source()?;
                rows.push(SearchResultRow::new_with_source(item_id, path, source));
            }
            let next_offset = match cursor.read_u8()? {
                0 => None,
                1 => Some(cursor.read_usize()?),
                _ => return Err(malformed("invalid optional offset tag")),
            };
            Ok(IpcPayload::Response(IpcResponse::Search {
                generation,
                rows,
                next_offset,
            }))
        }
        104 => Ok(IpcPayload::Response(IpcResponse::Cancelled)),
        105 => Ok(IpcPayload::Response(IpcResponse::Error {
            code: decode_error_code(cursor.read_u8()?)?,
            message: cursor.read_string()?,
        })),
        106 => Ok(IpcPayload::Response(IpcResponse::RebuildAccepted {
            target: cursor.read_string()?,
        })),
        107 => Ok(IpcPayload::Response(IpcResponse::FolderRoots {
            roots: cursor.read_folder_root_status_vec()?,
        })),
        108 => Ok(IpcPayload::Response(IpcResponse::FolderRootChanged {
            root: cursor.read_folder_root_status()?,
        })),
        109 => Ok(IpcPayload::Response(IpcResponse::FolderRootRemoved {
            id: cursor.read_string()?,
        })),
        110 => Ok(IpcPayload::Response(IpcResponse::FolderRootRebuilt {
            root: cursor.read_folder_root_status()?,
            generation: SnapshotGeneration::new(cursor.read_u64()?),
            indexed_entries: cursor.read_usize()?,
        })),
        111 => Ok(IpcPayload::Response(IpcResponse::FolderRootReconciled {
            root: cursor.read_folder_root_status()?,
            generation: SnapshotGeneration::new(cursor.read_u64()?),
            indexed_entries: cursor.read_usize()?,
        })),
        112 => Ok(IpcPayload::Response(IpcResponse::ShutdownAccepted)),
        113 => Ok(IpcPayload::Response(IpcResponse::DiagnosticsTimeline {
            timeline: cursor.read_health_timeline()?,
        })),
        114 => Ok(IpcPayload::Response(
            IpcResponse::PortableChildRestartedAccepted,
        )),
        _ => Err(malformed("unknown IPC payload tag")),
    }
}

fn decode_bool(value: u8) -> Result<bool, IpcError> {
    match value {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(malformed("invalid boolean tag")),
    }
}

fn write_string(output: &mut Vec<u8>, value: &str) {
    write_u64(output, value.len() as u64);
    output.extend_from_slice(value.as_bytes());
}

fn write_optional_string(output: &mut Vec<u8>, value: Option<&str>) {
    match value {
        Some(value) => {
            output.push(1);
            write_string(output, value);
        }
        None => output.push(0),
    }
}

fn write_string_vec(output: &mut Vec<u8>, values: &[String]) {
    write_u64(output, values.len() as u64);
    for value in values {
        write_string(output, value);
    }
}

fn write_volume_status_vec(output: &mut Vec<u8>, values: &[VolumeStatus]) {
    write_u64(output, values.len() as u64);
    for value in values {
        write_string(output, &value.root);
        output.push(encode_volume_freshness(value.freshness));
        write_optional_string(output, value.dirty_reason.as_deref());
    }
}

fn write_folder_root_status_vec(output: &mut Vec<u8>, values: &[FolderRootStatus]) {
    write_u64(output, values.len() as u64);
    for value in values {
        write_folder_root_status(output, value);
    }
}

fn write_folder_root_status(output: &mut Vec<u8>, value: &FolderRootStatus) {
    write_string(output, &value.id);
    write_string(output, &value.path);
    output.push(encode_folder_root_freshness(value.freshness));
    write_optional_string(output, value.detail.as_deref());
}

fn write_health_timeline(output: &mut Vec<u8>, timeline: &HealthTimeline) {
    write_u64(output, timeline.successful_reconciles().len() as u64);
    for (root_id, timestamp_ms) in timeline.successful_reconciles() {
        write_u64(output, root_id.slot());
        write_u64(output, *timestamp_ms);
    }
    write_u64(output, timeline.events().len() as u64);
    for event in timeline.events() {
        write_u64(output, event.timestamp_ms());
        output.push(encode_diagnostic_event_kind(event.kind()));
        write_diagnostic_subject(output, event.subject());
        output.push(encode_diagnostic_reason(event.reason()));
    }
}

fn write_diagnostic_subject(output: &mut Vec<u8>, subject: &DiagnosticSubject) {
    match subject {
        DiagnosticSubject::Service => output.push(1),
        DiagnosticSubject::FolderRoot(root_id) => {
            output.push(2);
            write_u64(output, root_id.slot());
        }
        DiagnosticSubject::PortableChild => output.push(3),
    }
}

fn write_search_result_source(output: &mut Vec<u8>, source: &SearchResultSource) {
    match source {
        SearchResultSource::Unknown => output.push(0),
        SearchResultSource::Volume { root } => {
            output.push(1);
            write_string(output, root);
        }
        SearchResultSource::FolderRoot { id } => {
            output.push(2);
            write_string(output, id);
        }
    }
}

fn write_optional_generation(output: &mut Vec<u8>, value: Option<SnapshotGeneration>) {
    match value {
        Some(value) => {
            output.push(1);
            write_u64(output, value.get());
        }
        None => output.push(0),
    }
}

fn write_u64(output: &mut Vec<u8>, value: u64) {
    output.extend_from_slice(&value.to_le_bytes());
}

struct ByteCursor<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> ByteCursor<'a> {
    const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    const fn is_empty(&self) -> bool {
        self.offset == self.bytes.len()
    }

    fn read_u8(&mut self) -> Result<u8, IpcError> {
        let Some(value) = self.bytes.get(self.offset).copied() else {
            return Err(malformed("unexpected end of IPC message"));
        };
        self.offset += 1;
        Ok(value)
    }

    fn read_u64(&mut self) -> Result<u64, IpcError> {
        if self.bytes.len().saturating_sub(self.offset) < 8 {
            return Err(malformed("unexpected end of IPC message"));
        }
        let mut raw = [0_u8; 8];
        raw.copy_from_slice(&self.bytes[self.offset..self.offset + 8]);
        self.offset += 8;
        Ok(u64::from_le_bytes(raw))
    }

    fn read_usize(&mut self) -> Result<usize, IpcError> {
        usize::try_from(self.read_u64()?).map_err(|_| malformed("integer value exceeds usize"))
    }

    fn read_string(&mut self) -> Result<String, IpcError> {
        let length = self.read_usize()?;
        if self.bytes.len().saturating_sub(self.offset) < length {
            return Err(malformed("string length exceeds IPC message"));
        }
        let raw = &self.bytes[self.offset..self.offset + length];
        self.offset += length;
        String::from_utf8(raw.to_vec()).map_err(|_| malformed("string is not valid UTF-8"))
    }

    fn read_optional_string(&mut self) -> Result<Option<String>, IpcError> {
        match self.read_u8()? {
            0 => Ok(None),
            1 => self.read_string().map(Some),
            _ => Err(malformed("invalid optional string tag")),
        }
    }

    fn read_optional_generation(&mut self) -> Result<Option<SnapshotGeneration>, IpcError> {
        match self.read_u8()? {
            0 => Ok(None),
            1 => self.read_u64().map(SnapshotGeneration::new).map(Some),
            _ => Err(malformed("invalid optional generation tag")),
        }
    }

    fn read_string_vec(&mut self) -> Result<Vec<String>, IpcError> {
        let count = self.read_usize()?;
        let mut values = Vec::with_capacity(count);
        for _ in 0..count {
            values.push(self.read_string()?);
        }
        Ok(values)
    }

    fn read_volume_status_vec(&mut self) -> Result<Vec<VolumeStatus>, IpcError> {
        let count = self.read_usize()?;
        let mut values = Vec::with_capacity(count);
        for _ in 0..count {
            values.push(VolumeStatus {
                root: self.read_string()?,
                freshness: decode_volume_freshness(self.read_u8()?)?,
                dirty_reason: self.read_optional_string()?,
            });
        }
        Ok(values)
    }

    fn read_folder_root_status_vec(&mut self) -> Result<Vec<FolderRootStatus>, IpcError> {
        let count = self.read_usize()?;
        let mut values = Vec::with_capacity(count);
        for _ in 0..count {
            values.push(self.read_folder_root_status()?);
        }
        Ok(values)
    }

    fn read_folder_root_status(&mut self) -> Result<FolderRootStatus, IpcError> {
        Ok(FolderRootStatus {
            id: self.read_string()?,
            path: self.read_string()?,
            freshness: decode_folder_root_freshness(self.read_u8()?)?,
            detail: self.read_optional_string()?,
        })
    }

    fn read_health_timeline(&mut self) -> Result<HealthTimeline, IpcError> {
        let successful_count = self.read_usize()?;
        let mut reconciles = BTreeMap::new();
        for _ in 0..successful_count {
            let root_id = DiagnosticRootId::assigned(self.read_u64()?);
            let timestamp_ms = self.read_u64()?;
            if reconciles.insert(root_id, timestamp_ms).is_some() {
                return Err(malformed("duplicate diagnostic reconciliation timestamp"));
            }
        }
        let event_count = self.read_usize()?;
        if event_count > MAX_HEALTH_EVENTS {
            return Err(malformed("too many diagnostic events"));
        }
        let mut events = Vec::with_capacity(event_count);
        for _ in 0..event_count {
            let timestamp_ms = self.read_u64()?;
            let kind = decode_diagnostic_event_kind(self.read_u8()?)?;
            let subject = self.read_diagnostic_subject()?;
            let reason = decode_diagnostic_reason(self.read_u8()?)?;
            events.push(diagnostic_event_from_parts(
                timestamp_ms,
                kind,
                subject,
                reason,
            )?);
        }
        Ok(HealthTimeline::from_events_and_successful_reconciles(
            events, reconciles,
        ))
    }

    fn read_diagnostic_subject(&mut self) -> Result<DiagnosticSubject, IpcError> {
        match self.read_u8()? {
            1 => Ok(DiagnosticSubject::Service),
            2 => Ok(DiagnosticSubject::FolderRoot(DiagnosticRootId::assigned(
                self.read_u64()?,
            ))),
            3 => Ok(DiagnosticSubject::PortableChild),
            _ => Err(malformed("unknown diagnostic subject tag")),
        }
    }

    fn read_search_result_source(&mut self) -> Result<SearchResultSource, IpcError> {
        match self.read_u8()? {
            0 => Ok(SearchResultSource::Unknown),
            1 => self.read_string().map(SearchResultSource::volume),
            2 => self.read_string().map(SearchResultSource::folder_root),
            _ => Err(malformed("unknown search result source tag")),
        }
    }
}

fn encode_health(value: ServiceHealth) -> u8 {
    match value {
        ServiceHealth::Starting => 1,
        ServiceHealth::Ready => 2,
        ServiceHealth::RebuildRequired => 3,
    }
}

fn decode_health(value: u8) -> Result<ServiceHealth, IpcError> {
    match value {
        1 => Ok(ServiceHealth::Starting),
        2 => Ok(ServiceHealth::Ready),
        3 => Ok(ServiceHealth::RebuildRequired),
        _ => Err(malformed("unknown service health tag")),
    }
}

fn encode_volume_freshness(value: VolumeFreshness) -> u8 {
    match value {
        VolumeFreshness::Fresh => 1,
        VolumeFreshness::Replaying => 2,
        VolumeFreshness::Dirty => 3,
        VolumeFreshness::RebuildRequired => 4,
    }
}

fn decode_volume_freshness(value: u8) -> Result<VolumeFreshness, IpcError> {
    match value {
        1 => Ok(VolumeFreshness::Fresh),
        2 => Ok(VolumeFreshness::Replaying),
        3 => Ok(VolumeFreshness::Dirty),
        4 => Ok(VolumeFreshness::RebuildRequired),
        _ => Err(malformed("unknown volume freshness")),
    }
}

fn encode_folder_root_freshness(value: FolderRootFreshness) -> u8 {
    match value {
        FolderRootFreshness::Fresh => 1,
        FolderRootFreshness::Stale => 2,
        FolderRootFreshness::Offline => 3,
    }
}

fn decode_folder_root_freshness(value: u8) -> Result<FolderRootFreshness, IpcError> {
    match value {
        1 => Ok(FolderRootFreshness::Fresh),
        2 => Ok(FolderRootFreshness::Stale),
        3 => Ok(FolderRootFreshness::Offline),
        _ => Err(malformed("unknown folder root freshness tag")),
    }
}

fn encode_folder_root_watch_event_kind(value: FolderRootWatchEventKind) -> u8 {
    match value {
        FolderRootWatchEventKind::Created => 1,
        FolderRootWatchEventKind::Modified => 2,
        FolderRootWatchEventKind::Removed => 3,
        FolderRootWatchEventKind::Renamed => 4,
        FolderRootWatchEventKind::Overflow => 5,
        FolderRootWatchEventKind::Offline => 6,
        FolderRootWatchEventKind::Online => 7,
    }
}

fn decode_folder_root_watch_event_kind(value: u8) -> Result<FolderRootWatchEventKind, IpcError> {
    match value {
        1 => Ok(FolderRootWatchEventKind::Created),
        2 => Ok(FolderRootWatchEventKind::Modified),
        3 => Ok(FolderRootWatchEventKind::Removed),
        4 => Ok(FolderRootWatchEventKind::Renamed),
        5 => Ok(FolderRootWatchEventKind::Overflow),
        6 => Ok(FolderRootWatchEventKind::Offline),
        7 => Ok(FolderRootWatchEventKind::Online),
        _ => Err(malformed("unknown folder root watch event kind")),
    }
}

fn encode_error_code(value: IpcErrorCode) -> u8 {
    match value {
        IpcErrorCode::UnsupportedVersion => 1,
        IpcErrorCode::MalformedMessage => 2,
        IpcErrorCode::RequestTooLarge => 3,
        IpcErrorCode::PageLimitExceeded => 4,
        IpcErrorCode::InvalidQuery => 5,
        IpcErrorCode::SearchCancelled => 6,
        IpcErrorCode::CancellationNotFound => 7,
        IpcErrorCode::PermissionDenied => 8,
        IpcErrorCode::AlreadyExists => 9,
        IpcErrorCode::NotFound => 10,
        IpcErrorCode::Overloaded => 11,
    }
}

fn decode_error_code(value: u8) -> Result<IpcErrorCode, IpcError> {
    match value {
        1 => Ok(IpcErrorCode::UnsupportedVersion),
        2 => Ok(IpcErrorCode::MalformedMessage),
        3 => Ok(IpcErrorCode::RequestTooLarge),
        4 => Ok(IpcErrorCode::PageLimitExceeded),
        5 => Ok(IpcErrorCode::InvalidQuery),
        6 => Ok(IpcErrorCode::SearchCancelled),
        7 => Ok(IpcErrorCode::CancellationNotFound),
        8 => Ok(IpcErrorCode::PermissionDenied),
        9 => Ok(IpcErrorCode::AlreadyExists),
        10 => Ok(IpcErrorCode::NotFound),
        11 => Ok(IpcErrorCode::Overloaded),
        _ => Err(malformed("unknown IPC error code")),
    }
}

fn encode_diagnostic_event_kind(value: DiagnosticEventKind) -> u8 {
    match value {
        DiagnosticEventKind::ServiceStarted => 1,
        DiagnosticEventKind::ServiceStopped => 2,
        DiagnosticEventKind::IpcDenied => 3,
        DiagnosticEventKind::WatcherFailed => 4,
        DiagnosticEventKind::ReconciliationSucceeded => 5,
        DiagnosticEventKind::ReconciliationFailed => 6,
        DiagnosticEventKind::PortableChildRestarted => 7,
    }
}

fn decode_diagnostic_event_kind(value: u8) -> Result<DiagnosticEventKind, IpcError> {
    match value {
        1 => Ok(DiagnosticEventKind::ServiceStarted),
        2 => Ok(DiagnosticEventKind::ServiceStopped),
        3 => Ok(DiagnosticEventKind::IpcDenied),
        4 => Ok(DiagnosticEventKind::WatcherFailed),
        5 => Ok(DiagnosticEventKind::ReconciliationSucceeded),
        6 => Ok(DiagnosticEventKind::ReconciliationFailed),
        7 => Ok(DiagnosticEventKind::PortableChildRestarted),
        _ => Err(malformed("unknown diagnostic event kind tag")),
    }
}

fn encode_diagnostic_reason(value: DiagnosticReason) -> u8 {
    match value {
        DiagnosticReason::None => 1,
        DiagnosticReason::AccessDenied => 2,
        DiagnosticReason::WatcherUnavailable => 3,
        DiagnosticReason::ReconciliationFailed => 4,
    }
}

fn decode_diagnostic_reason(value: u8) -> Result<DiagnosticReason, IpcError> {
    match value {
        1 => Ok(DiagnosticReason::None),
        2 => Ok(DiagnosticReason::AccessDenied),
        3 => Ok(DiagnosticReason::WatcherUnavailable),
        4 => Ok(DiagnosticReason::ReconciliationFailed),
        _ => Err(malformed("unknown diagnostic reason tag")),
    }
}

fn diagnostic_event_from_parts(
    timestamp_ms: u64,
    kind: DiagnosticEventKind,
    subject: DiagnosticSubject,
    reason: DiagnosticReason,
) -> Result<DiagnosticEvent, IpcError> {
    match (kind, subject, reason) {
        (
            DiagnosticEventKind::ServiceStarted,
            DiagnosticSubject::Service,
            DiagnosticReason::None,
        ) => Ok(DiagnosticEvent::service_started(timestamp_ms)),
        (
            DiagnosticEventKind::ServiceStopped,
            DiagnosticSubject::Service,
            DiagnosticReason::None,
        ) => Ok(DiagnosticEvent::service_stopped(timestamp_ms)),
        (
            DiagnosticEventKind::IpcDenied,
            DiagnosticSubject::Service,
            DiagnosticReason::AccessDenied,
        ) => Ok(DiagnosticEvent::ipc_denied(timestamp_ms)),
        (
            DiagnosticEventKind::WatcherFailed,
            DiagnosticSubject::FolderRoot(root_id),
            DiagnosticReason::WatcherUnavailable,
        ) => Ok(DiagnosticEvent::watcher_failed(root_id, timestamp_ms)),
        (
            DiagnosticEventKind::ReconciliationSucceeded,
            DiagnosticSubject::FolderRoot(root_id),
            DiagnosticReason::None,
        ) => Ok(DiagnosticEvent::reconciliation_succeeded(
            root_id,
            timestamp_ms,
        )),
        (
            DiagnosticEventKind::ReconciliationFailed,
            DiagnosticSubject::FolderRoot(root_id),
            DiagnosticReason::ReconciliationFailed,
        ) => Ok(DiagnosticEvent::reconciliation_failed(
            root_id,
            timestamp_ms,
        )),
        (
            DiagnosticEventKind::PortableChildRestarted,
            DiagnosticSubject::PortableChild,
            DiagnosticReason::None,
        ) => Ok(DiagnosticEvent::portable_child_restarted(timestamp_ms)),
        _ => Err(malformed("invalid diagnostic event shape")),
    }
}

fn malformed(message: impl Into<String>) -> IpcError {
    IpcError::new(IpcErrorCode::MalformedMessage, message)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NamedPipeName {
    segment: String,
    full_name: String,
}

impl NamedPipeName {
    pub fn new(segment: impl AsRef<str>) -> Result<Self, PipeTransportError> {
        let segment = segment.as_ref();
        if !is_valid_pipe_segment(segment) {
            return Err(PipeTransportError::new(
                PipeTransportErrorCode::InvalidPipeName,
                "pipe name must be a project-owned ffinder-* segment",
            ));
        }
        Ok(Self {
            segment: segment.to_owned(),
            full_name: format!(r"\\.\pipe\{segment}"),
        })
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.full_name
    }

    #[must_use]
    pub fn segment(&self) -> &str {
        &self.segment
    }

    #[cfg(windows)]
    fn to_wide_null(&self) -> Vec<u16> {
        self.full_name.encode_utf16().chain([0]).collect()
    }
}

fn is_valid_pipe_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment.len() <= 128
        && segment.starts_with("ffinder-")
        && segment
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

pub struct PipeFrame;

impl PipeFrame {
    pub const MAX_PAYLOAD_BYTES: usize = MAX_REQUEST_BYTES;

    pub fn encode(payload: &[u8]) -> Result<Vec<u8>, PipeTransportError> {
        if payload.len() > Self::MAX_PAYLOAD_BYTES {
            return Err(PipeTransportError::new(
                PipeTransportErrorCode::FrameTooLarge,
                "pipe frame payload exceeds maximum size",
            ));
        }
        let mut output = Vec::with_capacity(4 + payload.len());
        output.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        output.extend_from_slice(payload);
        Ok(output)
    }

    pub fn decode(frame: &[u8]) -> Result<Vec<u8>, PipeTransportError> {
        if frame.len() < 4 {
            return Err(PipeTransportError::new(
                PipeTransportErrorCode::TruncatedFrame,
                "pipe frame is missing the length prefix",
            ));
        }
        let mut raw_len = [0_u8; 4];
        raw_len.copy_from_slice(&frame[..4]);
        let payload_len = u32::from_le_bytes(raw_len) as usize;
        if payload_len > Self::MAX_PAYLOAD_BYTES {
            return Err(PipeTransportError::new(
                PipeTransportErrorCode::FrameTooLarge,
                "pipe frame payload exceeds maximum size",
            ));
        }
        if frame.len() - 4 != payload_len {
            return Err(PipeTransportError::new(
                PipeTransportErrorCode::TruncatedFrame,
                "pipe frame payload length does not match available bytes",
            ));
        }
        Ok(frame[4..].to_vec())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PipeSecurityDescriptor {
    sddl: String,
}

impl PipeSecurityDescriptor {
    #[must_use]
    pub fn default_local_service() -> Self {
        Self {
            sddl: "D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;OW)(A;;GRGW;;;AU)".to_owned(),
        }
    }

    #[must_use]
    pub fn sddl(&self) -> &str {
        &self.sddl
    }

    #[must_use]
    pub fn allows_local_system(&self) -> bool {
        self.sddl.contains("(A;;GA;;;SY)")
    }

    #[must_use]
    pub fn allows_builtin_administrators(&self) -> bool {
        self.sddl.contains("(A;;GA;;;BA)")
    }

    #[must_use]
    pub fn allows_authenticated_users_read_write(&self) -> bool {
        self.sddl.contains("(A;;GRGW;;;AU)")
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PipeTransportErrorCode {
    InvalidPipeName,
    InvalidSecurityDescriptor,
    FrameTooLarge,
    TruncatedFrame,
    IpcDecodeFailed,
    IdentityCaptureFailed,
    Win32,
    /// A stop signal interrupted an in-flight pipe operation; the serve loop
    /// treats this as a clean shutdown rather than a failure.
    Stopped,
    UnsupportedPlatform,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PipeTransportError {
    code: PipeTransportErrorCode,
    message: String,
    win32_code: Option<u32>,
}

impl PipeTransportError {
    #[must_use]
    pub fn new(code: PipeTransportErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            win32_code: None,
        }
    }

    #[cfg(windows)]
    fn win32(operation: &'static str) -> Self {
        let code = unsafe { pipe_sys::GetLastError() };
        Self {
            code: PipeTransportErrorCode::Win32,
            message: operation.to_owned(),
            win32_code: Some(code),
        }
    }

    #[must_use]
    pub const fn code(&self) -> PipeTransportErrorCode {
        self.code
    }
}

pub struct NamedPipeTransport;

impl NamedPipeTransport {
    pub fn serve_one(
        pipe_name: &NamedPipeName,
        service: &ServiceCore,
    ) -> Result<(), PipeTransportError> {
        serve_one_platform(pipe_name, service)
    }

    pub fn send_request(
        pipe_name: &NamedPipeName,
        identity: ClientIdentity,
        request: IpcRequest,
    ) -> Result<IpcResponse, PipeTransportError> {
        send_request_platform(pipe_name, identity, request)
    }
}

/// Bounds for concurrent named-pipe connection workers and queued requests.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ConcurrentServerLimits {
    max_active_connections: usize,
    max_queued_requests: usize,
}

/// Test-only coordination for deterministic concurrent-dispatch integration
/// tests. It is inert unless an integration test explicitly installs it.
#[cfg(all(windows, feature = "test-dispatch-barrier"))]
#[doc(hidden)]
pub struct ConcurrentDispatchTestBarrier {
    search_dispatch_started: Receiver<()>,
    cancel_queued: Receiver<()>,
    release_search: SyncSender<()>,
}

/// Test-only coordination for the timed accept/cancellation boundary. It
/// deliberately makes cancellation unavailable after the accept timeout, so a
/// test can complete that real pending connection before the operation is
/// drained.
#[cfg(all(windows, feature = "test-dispatch-barrier"))]
#[doc(hidden)]
pub struct ConcurrentAcceptCancellationTestHook {
    cancellation_attempted: Receiver<()>,
    release_cancellation: SyncSender<()>,
}

#[cfg(all(windows, feature = "test-dispatch-barrier"))]
struct ConcurrentDispatchTestBarrierState {
    search_request_id: RequestId,
    cancel_request_id: RequestId,
    search_dispatch_started: SyncSender<()>,
    cancel_queued: SyncSender<()>,
    release_search: Mutex<Receiver<()>>,
}

#[cfg(all(windows, feature = "test-dispatch-barrier"))]
struct ConcurrentAcceptCancellationTestHookState {
    pipe_name: String,
    cancellation_attempted: SyncSender<()>,
    release_cancellation: Mutex<Receiver<()>>,
}

#[cfg(all(windows, feature = "test-dispatch-barrier"))]
static CONCURRENT_DISPATCH_TEST_BARRIER: OnceLock<
    Mutex<Option<Arc<ConcurrentDispatchTestBarrierState>>>,
> = OnceLock::new();

#[cfg(all(windows, feature = "test-dispatch-barrier"))]
static CONCURRENT_ACCEPT_CANCELLATION_TEST_HOOK: OnceLock<
    Mutex<Option<Arc<ConcurrentAcceptCancellationTestHookState>>>,
> = OnceLock::new();

#[cfg(all(windows, feature = "test-dispatch-barrier"))]
impl ConcurrentDispatchTestBarrier {
    /// Installs a one-shot dispatcher gate for the supplied request IDs.
    pub fn install(
        search_request_id: RequestId,
        cancel_request_id: RequestId,
    ) -> Result<Self, &'static str> {
        let slot = CONCURRENT_DISPATCH_TEST_BARRIER.get_or_init(|| Mutex::new(None));
        let mut slot = slot
            .lock()
            .map_err(|_| "test dispatch barrier mutex poisoned")?;
        if slot.is_some() {
            return Err("a concurrent dispatch test barrier is already installed");
        }

        let (search_dispatch_started_tx, search_dispatch_started) = mpsc::sync_channel(1);
        let (cancel_queued_tx, cancel_queued) = mpsc::sync_channel(1);
        let (release_search, release_search_rx) = mpsc::sync_channel(1);
        *slot = Some(Arc::new(ConcurrentDispatchTestBarrierState {
            search_request_id,
            cancel_request_id,
            search_dispatch_started: search_dispatch_started_tx,
            cancel_queued: cancel_queued_tx,
            release_search: Mutex::new(release_search_rx),
        }));

        Ok(Self {
            search_dispatch_started,
            cancel_queued,
            release_search,
        })
    }

    #[must_use]
    pub fn wait_until_search_is_dispatching(&self, timeout: Duration) -> bool {
        self.search_dispatch_started.recv_timeout(timeout).is_ok()
    }

    #[must_use]
    pub fn wait_until_cancel_is_queued(&self, timeout: Duration) -> bool {
        self.cancel_queued.recv_timeout(timeout).is_ok()
    }

    pub fn release_search(&self) {
        let _ = self.release_search.send(());
    }
}

#[cfg(all(windows, feature = "test-dispatch-barrier"))]
impl ConcurrentAcceptCancellationTestHook {
    /// Installs a one-shot cancellation-failure injection for a timed accept.
    pub fn install_cancellation_failure(pipe_name: &NamedPipeName) -> Result<Self, &'static str> {
        let slot = CONCURRENT_ACCEPT_CANCELLATION_TEST_HOOK.get_or_init(|| Mutex::new(None));
        let mut slot = slot
            .lock()
            .map_err(|_| "accept cancellation test hook mutex poisoned")?;
        if slot.is_some() {
            return Err("an accept cancellation test hook is already installed");
        }

        let (cancellation_attempted_tx, cancellation_attempted) = mpsc::sync_channel(1);
        let (release_cancellation, release_cancellation_rx) = mpsc::sync_channel(1);
        *slot = Some(Arc::new(ConcurrentAcceptCancellationTestHookState {
            pipe_name: pipe_name.as_str().to_owned(),
            cancellation_attempted: cancellation_attempted_tx,
            release_cancellation: Mutex::new(release_cancellation_rx),
        }));

        Ok(Self {
            cancellation_attempted,
            release_cancellation,
        })
    }

    #[must_use]
    pub fn wait_until_cancellation_is_attempted(&self, timeout: Duration) -> bool {
        self.cancellation_attempted.recv_timeout(timeout).is_ok()
    }

    pub fn release_cancellation(&self) {
        let _ = self.release_cancellation.send(());
    }
}

#[cfg(all(windows, feature = "test-dispatch-barrier"))]
impl Drop for ConcurrentDispatchTestBarrier {
    fn drop(&mut self) {
        let _ = self.release_search.try_send(());
        if let Some(slot) = CONCURRENT_DISPATCH_TEST_BARRIER.get()
            && let Ok(mut slot) = slot.lock()
        {
            *slot = None;
        }
    }
}

#[cfg(all(windows, feature = "test-dispatch-barrier"))]
impl Drop for ConcurrentAcceptCancellationTestHook {
    fn drop(&mut self) {
        let _ = self.release_cancellation.try_send(());
        if let Some(slot) = CONCURRENT_ACCEPT_CANCELLATION_TEST_HOOK.get()
            && let Ok(mut slot) = slot.lock()
        {
            *slot = None;
        }
    }
}

#[cfg(all(windows, feature = "test-dispatch-barrier"))]
fn concurrent_dispatch_test_barrier() -> Option<Arc<ConcurrentDispatchTestBarrierState>> {
    CONCURRENT_DISPATCH_TEST_BARRIER
        .get()
        .and_then(|slot| slot.lock().ok().and_then(|slot| slot.clone()))
}

#[cfg(all(windows, feature = "test-dispatch-barrier"))]
fn inject_accept_cancellation_failure(pipe_name: &NamedPipeName) -> bool {
    let Some(hook) = CONCURRENT_ACCEPT_CANCELLATION_TEST_HOOK
        .get()
        .and_then(|slot| {
            slot.lock().ok().and_then(|mut slot| {
                if slot
                    .as_ref()
                    .is_some_and(|hook| hook.pipe_name == pipe_name.as_str())
                {
                    slot.take()
                } else {
                    None
                }
            })
        })
    else {
        return false;
    };

    let _ = hook.cancellation_attempted.send(());
    if let Ok(release_cancellation) = hook.release_cancellation.lock() {
        let _ = release_cancellation.recv();
    }
    true
}

#[cfg(all(windows, feature = "test-dispatch-barrier"))]
fn block_test_search_dispatch(request_id: RequestId) {
    let Some(barrier) = concurrent_dispatch_test_barrier() else {
        return;
    };
    if barrier.search_request_id != request_id {
        return;
    }

    let _ = barrier.search_dispatch_started.send(());
    if let Ok(release_search) = barrier.release_search.lock() {
        let _ = release_search.recv();
    }
}

#[cfg(all(windows, feature = "test-dispatch-barrier"))]
fn signal_test_cancel_queue_admission(request_id: RequestId) {
    let Some(barrier) = concurrent_dispatch_test_barrier() else {
        return;
    };
    if barrier.cancel_request_id == request_id {
        let _ = barrier.cancel_queued.send(());
    }
}

impl ConcurrentServerLimits {
    /// Creates limits when both bounds are usable nonzero values.
    #[must_use]
    pub const fn new(max_active_connections: usize, max_queued_requests: usize) -> Option<Self> {
        if max_active_connections == 0 || max_queued_requests == 0 {
            return None;
        }

        Some(Self {
            max_active_connections,
            max_queued_requests,
        })
    }

    /// Small bounded values suitable for deterministic transport tests.
    #[must_use]
    pub const fn for_tests() -> Self {
        Self {
            max_active_connections: 2,
            max_queued_requests: 2,
        }
    }

    #[must_use]
    pub const fn max_active_connections(&self) -> usize {
        self.max_active_connections
    }

    #[must_use]
    pub const fn max_queued_requests(&self) -> usize {
        self.max_queued_requests
    }
}

impl Default for ConcurrentServerLimits {
    fn default() -> Self {
        Self {
            max_active_connections: 64,
            max_queued_requests: 128,
        }
    }
}

pub struct NamedPipeDevServer;

impl NamedPipeDevServer {
    pub fn serve_request_count(
        pipe_name: &NamedPipeName,
        service: &ServiceCore,
        request_count: usize,
    ) -> Result<usize, PipeTransportError> {
        let mut served = 0_usize;
        while served < request_count {
            NamedPipeTransport::serve_one(pipe_name, service)?;
            served += 1;
        }
        Ok(served)
    }

    /// Serve requests until either `stop` is signaled while waiting for a
    /// client, or an accepted `IpcRequest::Shutdown` marks the service core
    /// as shutdown-requested. Returns the number of served requests.
    pub fn serve_until_stopped(
        pipe_name: &NamedPipeName,
        service: &ServiceCore,
        stop: &StopSignal,
    ) -> Result<usize, PipeTransportError> {
        serve_until_stopped_platform(pipe_name, service, stop, None)
    }

    /// Like [`Self::serve_until_stopped`], but invokes `tick` at least every
    /// `tick_interval` even while no client is connecting, so the caller can
    /// run periodic background work (watcher draining, reconciliation) on
    /// the serving thread. If a tick leaves the service core
    /// shutdown-requested, the loop exits cleanly.
    pub fn serve_until_stopped_with_tick(
        pipe_name: &NamedPipeName,
        service: &ServiceCore,
        stop: &StopSignal,
        tick_interval: Duration,
        tick: &mut dyn FnMut(&ServiceCore),
    ) -> Result<usize, PipeTransportError> {
        serve_until_stopped_platform(pipe_name, service, stop, Some((tick_interval, tick)))
    }

    /// Serves local named-pipe clients concurrently while a single dispatcher
    /// remains the sole owner of `service`.
    pub fn serve_until_stopped_concurrent(
        pipe_name: &NamedPipeName,
        service: &ServiceCore,
        stop: &StopSignal,
        limits: ConcurrentServerLimits,
    ) -> Result<usize, PipeTransportError> {
        serve_until_stopped_concurrent_platform(pipe_name, service, stop, limits, None)
    }

    /// Like [`Self::serve_until_stopped_concurrent`], with periodic work
    /// executed by the single service-owning dispatcher while no request is
    /// ready to dispatch.
    pub fn serve_until_stopped_concurrent_with_tick(
        pipe_name: &NamedPipeName,
        service: &ServiceCore,
        stop: &StopSignal,
        limits: ConcurrentServerLimits,
        tick_interval: Duration,
        tick: &mut dyn FnMut(&ServiceCore),
    ) -> Result<usize, PipeTransportError> {
        serve_until_stopped_concurrent_platform(
            pipe_name,
            service,
            stop,
            limits,
            Some((tick_interval, tick)),
        )
    }
}

/// Periodic tick callback with its interval for interruptible serving.
type ServeTick<'a> = (Duration, &'a mut dyn FnMut(&ServiceCore));

#[cfg(windows)]
struct DispatchItem {
    request_id: RequestId,
    client_sid: String,
    client_is_admin: bool,
    request: IpcRequest,
    reply: SyncSender<IpcResponse>,
    delivered: Receiver<()>,
}

#[cfg(windows)]
struct WorkerCompletion {
    id: usize,
}

#[cfg(windows)]
#[derive(Clone, Copy)]
enum ConcurrentWorkerKind {
    Admitted,
    Overload,
}

#[cfg(windows)]
struct ConcurrentWorker {
    kind: ConcurrentWorkerKind,
    handle: JoinHandle<()>,
}

/// Maximum time an accepted shutdown waits for a client to consume its framed
/// response before stopping the server and cancelling the worker's synchronous
/// flush. Local clients normally consume responses immediately; this cap keeps
/// a non-reading client from holding shutdown hostage.
#[cfg(windows)]
const SHUTDOWN_RESPONSE_DELIVERY_TIMEOUT: Duration = Duration::from_millis(250);

#[cfg(windows)]
enum ConcurrentAccept {
    Connected(PipeHandle),
    Stopped,
    TimedOut,
}

/// Cloneable signal used to unblock a pending named-pipe accept so a
/// stopping service can exit its serve loop promptly.
#[cfg(windows)]
#[derive(Clone)]
pub struct StopSignal {
    event: Arc<OwnedEventHandle>,
}

#[cfg(windows)]
impl StopSignal {
    /// Creates a non-signaled stop signal backed by a Win32 manual-reset
    /// event, so once signaled it stays signaled for every waiter.
    pub fn new() -> Result<Self, PipeTransportError> {
        Ok(Self {
            event: Arc::new(OwnedEventHandle::new_manual_reset()?),
        })
    }

    /// Signals every current and future waiter to stop.
    pub fn signal(&self) {
        // SAFETY: `self.event.raw` is a live event handle owned by the Arc'd
        // RAII wrapper; SetEvent on an event handle is documented and safe to
        // call from any thread.
        unsafe {
            let _ = pipe_sys::SetEvent(self.event.raw);
        }
    }

    fn is_signaled(&self) -> bool {
        unsafe { pipe_sys::WaitForSingleObject(self.raw_handle(), 0) == pipe_sys::WAIT_OBJECT_0 }
    }

    fn raw_handle(&self) -> pipe_sys::Handle {
        self.event.raw
    }
}

/// Cloneable signal used to unblock a pending named-pipe accept; the
/// named-pipe transport is only implemented on Windows.
#[cfg(not(windows))]
#[derive(Clone)]
pub struct StopSignal;

#[cfg(not(windows))]
impl StopSignal {
    pub fn new() -> Result<Self, PipeTransportError> {
        Err(PipeTransportError::new(
            PipeTransportErrorCode::UnsupportedPlatform,
            "named-pipe transport is only implemented on Windows",
        ))
    }

    pub fn signal(&self) {}
}

/// Private RAII wrapper owning a Win32 event handle and closing it on drop.
#[cfg(windows)]
struct OwnedEventHandle {
    raw: pipe_sys::Handle,
}

#[cfg(windows)]
impl OwnedEventHandle {
    fn new_manual_reset() -> Result<Self, PipeTransportError> {
        // SAFETY: CreateEventW with null attributes and name creates an
        // unnamed manual-reset (TRUE), initially non-signaled (FALSE) event;
        // failure is reported as a null handle.
        let raw = unsafe { pipe_sys::CreateEventW(null_mut(), 1, 0, null()) };
        if raw.is_null() {
            return Err(PipeTransportError::win32("CreateEventW"));
        }
        Ok(Self { raw })
    }
}

// SAFETY: Win32 event handles are process-wide kernel objects that may be
// signaled, waited on, and closed from any thread.
#[cfg(windows)]
unsafe impl Send for OwnedEventHandle {}
#[cfg(windows)]
unsafe impl Sync for OwnedEventHandle {}

#[cfg(windows)]
impl Drop for OwnedEventHandle {
    fn drop(&mut self) {
        unsafe {
            let _ = pipe_sys::CloseHandle(self.raw);
        }
    }
}

#[cfg(not(windows))]
fn serve_one_platform(
    _pipe_name: &NamedPipeName,
    _service: &ServiceCore,
) -> Result<(), PipeTransportError> {
    Err(PipeTransportError::new(
        PipeTransportErrorCode::UnsupportedPlatform,
        "named-pipe transport is only implemented on Windows",
    ))
}

#[cfg(not(windows))]
fn send_request_platform(
    _pipe_name: &NamedPipeName,
    _identity: ClientIdentity,
    _request: IpcRequest,
) -> Result<IpcResponse, PipeTransportError> {
    Err(PipeTransportError::new(
        PipeTransportErrorCode::UnsupportedPlatform,
        "named-pipe transport is only implemented on Windows",
    ))
}

#[cfg(not(windows))]
fn serve_until_stopped_platform(
    _pipe_name: &NamedPipeName,
    _service: &ServiceCore,
    _stop: &StopSignal,
    _tick: Option<ServeTick<'_>>,
) -> Result<usize, PipeTransportError> {
    Err(PipeTransportError::new(
        PipeTransportErrorCode::UnsupportedPlatform,
        "named-pipe transport is only implemented on Windows",
    ))
}

#[cfg(not(windows))]
fn serve_until_stopped_concurrent_platform(
    _pipe_name: &NamedPipeName,
    _service: &ServiceCore,
    _stop: &StopSignal,
    _limits: ConcurrentServerLimits,
    _tick: Option<ServeTick<'_>>,
) -> Result<usize, PipeTransportError> {
    Err(PipeTransportError::new(
        PipeTransportErrorCode::UnsupportedPlatform,
        "named-pipe transport is only implemented on Windows",
    ))
}

#[cfg(windows)]
fn serve_one_platform(
    pipe_name: &NamedPipeName,
    service: &ServiceCore,
) -> Result<(), PipeTransportError> {
    let pipe = PipeHandle::create_server(pipe_name)?;
    pipe.connect()?;
    serve_connected_request(&pipe, service)
}

/// Transport-owned request details decoded from one connected named-pipe
/// client. The envelope identity is deliberately excluded: the only trusted
/// identity is captured from the client's impersonation token.
#[cfg(windows)]
struct DecodedConnectedRequest {
    request_id: RequestId,
    client_sid: String,
    client_is_admin: bool,
    request: IpcRequest,
}

#[cfg(windows)]
enum DecodedConnectedEnvelope {
    Request(DecodedConnectedRequest),
    Response(RequestId),
}

#[cfg(windows)]
fn decode_connected_request(
    pipe: &PipeHandle,
) -> Result<DecodedConnectedEnvelope, PipeTransportError> {
    let request_bytes = pipe.read_frame()?;
    let client = pipe.capture_client_identity()?;
    let envelope = IpcEnvelope::decode(&request_bytes).map_err(|error| {
        PipeTransportError::new(
            PipeTransportErrorCode::IpcDecodeFailed,
            format!("IPC request decode failed: {:?}", error.code()),
        )
    })?;
    let IpcPayload::Request(request) = envelope.payload() else {
        return Ok(DecodedConnectedEnvelope::Response(envelope.request_id()));
    };
    Ok(DecodedConnectedEnvelope::Request(DecodedConnectedRequest {
        request_id: envelope.request_id(),
        client_sid: client.sid,
        client_is_admin: client.is_admin,
        request: request.clone(),
    }))
}

#[cfg(windows)]
fn write_connected_response(
    pipe: &PipeHandle,
    request_id: RequestId,
    response: IpcResponse,
) -> Result<(), PipeTransportError> {
    pipe.write_frame(&IpcEnvelope::response(request_id, response).encode())?;
    pipe.flush()?;
    pipe.disconnect()?;
    Ok(())
}

/// Serves exactly one sequential request/response exchange. The sequential
/// methods keep their compatibility behavior while dispatch remains isolated
/// from transport decoding.
#[cfg(windows)]
fn serve_connected_request(
    pipe: &PipeHandle,
    service: &ServiceCore,
) -> Result<(), PipeTransportError> {
    match decode_connected_request(pipe)? {
        DecodedConnectedEnvelope::Request(request) => {
            let response = service.handle_request_for_client(
                &request.client_sid,
                request.client_is_admin,
                request.request,
            );
            write_connected_response(pipe, request.request_id, response)
        }
        DecodedConnectedEnvelope::Response(request_id) => write_connected_response(
            pipe,
            request_id,
            IpcResponse::Error {
                code: IpcErrorCode::MalformedMessage,
                message: "server expected request envelope".to_owned(),
            },
        ),
    }
}

/// Serve loop with an interruptible accept.
///
/// Each iteration creates a fresh overlapped pipe instance and starts an
/// asynchronous `ConnectNamedPipe`, then waits on
/// `WaitForMultipleObjects(stop_event, connect_event)`: the stop signal
/// cancels the pending accept and returns, while a completed connect serves
/// exactly one request through [`serve_connected_request`]. After a served
/// request the loop also exits when the service core reports that an
/// authorized shutdown request was accepted.
#[cfg(windows)]
fn serve_until_stopped_platform(
    pipe_name: &NamedPipeName,
    service: &ServiceCore,
    stop: &StopSignal,
    tick: Option<ServeTick<'_>>,
) -> Result<usize, PipeTransportError> {
    let mut served = 0_usize;
    let (tick_interval, mut tick) = match tick {
        Some((interval, tick)) => (Some(interval), Some(tick)),
        None => (None, None),
    };
    let mut last_tick = Instant::now();
    let mut run_tick_if_due = |last_tick: &mut Instant, service: &ServiceCore| -> bool {
        if let (Some(interval), Some(tick)) = (tick_interval, tick.as_mut())
            && last_tick.elapsed() >= interval
        {
            tick(service);
            *last_tick = Instant::now();
            return service.shutdown_requested();
        }
        false
    };
    loop {
        // Run periodic work first so a busy accept loop cannot starve ticks.
        if run_tick_if_due(&mut last_tick, service) {
            return Ok(served);
        }
        // A continuously reconnecting client can keep completing the accept
        // synchronously (ERROR_PIPE_CONNECTED), so check the stop signal
        // before committing to a fresh instance.
        // SAFETY: zero-timeout WaitForSingleObject on a live event handle is
        // a non-blocking signaled-state probe.
        let stop_wait = unsafe { pipe_sys::WaitForSingleObject(stop.raw_handle(), 0) };
        if stop_wait == pipe_sys::WAIT_OBJECT_0 {
            return Ok(served);
        }
        // Overlapped-accept unsafe boundary. Documented Win32 APIs used:
        // CreateNamedPipeW (FILE_FLAG_OVERLAPPED), CreateEventW,
        // ConnectNamedPipe (asynchronous form with an OVERLAPPED whose
        // hEvent is a manual-reset event), WaitForMultipleObjects,
        // WaitForSingleObject, GetOverlappedResult, and CancelIo. The
        // OVERLAPPED structure and its event must outlive the pending
        // connect, so the stop path cancels the I/O and drains completion
        // before either goes out of scope.
        let pipe = PipeHandle::create_server_overlapped(pipe_name, stop, 1)?;
        let connect_event = OwnedEventHandle::new_manual_reset()?;
        let mut overlapped = pipe_sys::Overlapped {
            internal: 0,
            internal_high: 0,
            offset: 0,
            offset_high: 0,
            h_event: connect_event.raw,
        };
        let mut connected = unsafe {
            pipe_sys::ConnectNamedPipe(
                pipe.raw,
                (&mut overlapped as *mut pipe_sys::Overlapped).cast::<c_void>(),
            )
        } != 0;
        if !connected {
            match unsafe { pipe_sys::GetLastError() } {
                pipe_sys::ERROR_PIPE_CONNECTED => connected = true,
                pipe_sys::ERROR_IO_PENDING => {}
                error => {
                    return Err(PipeTransportError {
                        code: PipeTransportErrorCode::Win32,
                        message: "ConnectNamedPipe".to_owned(),
                        win32_code: Some(error),
                    });
                }
            }
        }
        if !connected {
            let handles = [stop.raw_handle(), connect_event.raw];
            loop {
                let timeout_ms = match tick_interval {
                    Some(interval) => {
                        let remaining = interval.saturating_sub(last_tick.elapsed());
                        (remaining.as_millis() as u32).max(1)
                    }
                    None => pipe_sys::INFINITE,
                };
                let wait =
                    unsafe { pipe_sys::WaitForMultipleObjects(2, handles.as_ptr(), 0, timeout_ms) };
                if wait == pipe_sys::WAIT_OBJECT_0 {
                    // Stop signaled: cancel the pending connect and wait for
                    // the cancellation to complete so the kernel no longer
                    // references the stack-allocated OVERLAPPED before it
                    // drops.
                    cancel_pending_overlapped(&pipe, &mut overlapped);
                    return Ok(served);
                } else if wait == pipe_sys::WAIT_OBJECT_0 + 1 {
                    let mut transferred = 0_u32;
                    let completed = unsafe {
                        pipe_sys::GetOverlappedResult(
                            pipe.raw,
                            (&mut overlapped as *mut pipe_sys::Overlapped).cast::<c_void>(),
                            &mut transferred,
                            0,
                        )
                    } != 0;
                    if !completed {
                        return Err(PipeTransportError::win32("GetOverlappedResult"));
                    }
                    break;
                } else if wait == pipe_sys::WAIT_TIMEOUT {
                    // Periodic tick while the accept stays pending.
                    if run_tick_if_due(&mut last_tick, service) {
                        cancel_pending_overlapped(&pipe, &mut overlapped);
                        return Ok(served);
                    }
                } else {
                    // Capture the wait failure before cancellation clobbers
                    // the thread's last error.
                    let error = unsafe { pipe_sys::GetLastError() };
                    cancel_pending_overlapped(&pipe, &mut overlapped);
                    return Err(PipeTransportError {
                        code: PipeTransportErrorCode::Win32,
                        message: "WaitForMultipleObjects".to_owned(),
                        win32_code: Some(error),
                    });
                }
            }
        }
        match serve_connected_request(&pipe, service) {
            Ok(()) => {
                served += 1;
                if service.shutdown_requested() {
                    return Ok(served);
                }
            }
            Err(error) if error.code() == PipeTransportErrorCode::Stopped => {
                // Stop signal interrupted the in-flight request: clean exit.
                return Ok(served);
            }
            Err(_) => {
                // Per-connection failure (truncated/oversized frame, decode
                // failure, broken pipe, identity capture failure): a faulty
                // client must not terminate the serve loop. Drop this
                // instance and keep accepting.
            }
        }
    }
}

#[cfg(windows)]
fn serve_until_stopped_concurrent_platform(
    pipe_name: &NamedPipeName,
    service: &ServiceCore,
    stop: &StopSignal,
    limits: ConcurrentServerLimits,
    tick: Option<ServeTick<'_>>,
) -> Result<usize, PipeTransportError> {
    let (dispatch_tx, dispatch_rx) = mpsc::sync_channel(limits.max_queued_requests());
    let accept_pipe = pipe_name.clone();
    let accept_stop = stop.clone();
    let acceptor = thread::spawn(move || {
        let result = serve_concurrent_acceptor(&accept_pipe, &accept_stop, limits, dispatch_tx);
        if result.is_err() {
            // A failed acceptor can otherwise leave the dispatcher waiting on
            // a sender held by an in-flight worker. Wake all stop-aware paths
            // before returning the original error to the owning thread.
            accept_stop.signal();
        }
        result
    });

    let served = serve_concurrent_dispatcher(service, stop, dispatch_rx, tick);
    // Shutdown is idempotent and wakes both the pending accept and every
    // worker's stop-aware overlapped I/O before joining their owner thread.
    stop.signal();
    let accept_result = acceptor.join().map_err(|_| {
        PipeTransportError::new(
            PipeTransportErrorCode::Win32,
            "concurrent named-pipe acceptor thread panicked",
        )
    })?;
    accept_result?;
    Ok(served)
}

#[cfg(windows)]
fn serve_concurrent_dispatcher(
    service: &ServiceCore,
    stop: &StopSignal,
    dispatch_rx: Receiver<DispatchItem>,
    tick: Option<ServeTick<'_>>,
) -> usize {
    let (tick_interval, mut tick) = match tick {
        Some((interval, tick)) => (Some(interval), Some(tick)),
        None => (None, None),
    };
    let mut last_tick = Instant::now();
    let mut served = 0_usize;

    while !stop.is_signaled() {
        let timeout = match tick_interval {
            Some(interval) => interval
                .saturating_sub(last_tick.elapsed())
                .max(Duration::from_millis(1)),
            None => Duration::from_millis(50),
        };
        match dispatch_rx.recv_timeout(timeout) {
            Ok(item) => {
                #[cfg(all(windows, feature = "test-dispatch-barrier"))]
                block_test_search_dispatch(item.request_id);
                let response = service.handle_request_for_client(
                    &item.client_sid,
                    item.client_is_admin,
                    item.request,
                );
                let shutdown_requested = service.shutdown_requested();
                let _ = item.reply.send(response);
                served += 1;
                if shutdown_requested {
                    // Do not cancel an accepted shutdown response before its
                    // worker has written it (or observed that the client
                    // closed). A non-reading client cannot hold shutdown
                    // indefinitely: timeout takes the stop/cancellation path.
                    let _ = item
                        .delivered
                        .recv_timeout(SHUTDOWN_RESPONSE_DELIVERY_TIMEOUT);
                    stop.signal();
                    break;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }

        if let (Some(interval), Some(tick)) = (tick_interval, tick.as_mut())
            && last_tick.elapsed() >= interval
        {
            tick(service);
            last_tick = Instant::now();
            if service.shutdown_requested() {
                stop.signal();
                break;
            }
        }
    }
    served
}

#[cfg(windows)]
fn serve_concurrent_acceptor(
    pipe_name: &NamedPipeName,
    stop: &StopSignal,
    limits: ConcurrentServerLimits,
    dispatch: SyncSender<DispatchItem>,
) -> Result<(), PipeTransportError> {
    let max_overload_connections = limits.max_active_connections();
    let (completion_tx, completion_rx) = mpsc::sync_channel(
        limits
            .max_active_connections()
            .saturating_add(max_overload_connections),
    );
    let mut workers = BTreeMap::<usize, ConcurrentWorker>::new();
    let mut active_connections = 0_usize;
    let mut overload_connections = 0_usize;
    let mut next_worker_id = 0_usize;

    while !stop.is_signaled() {
        reap_completed_workers(
            &completion_rx,
            &mut workers,
            &mut active_connections,
            &mut overload_connections,
        );
        let pipe = match accept_connected_concurrent_pipe(pipe_name, stop)? {
            ConcurrentAccept::Connected(pipe) => pipe,
            ConcurrentAccept::Stopped => break,
            // Timed accepts keep completed worker joins and their capacity
            // permits from accumulating while the server is otherwise idle.
            ConcurrentAccept::TimedOut => continue,
        };
        // A client can connect between the top-of-loop reaper and this
        // completed accept. Reap again before deciding admission so a worker
        // that completed during that window releases its slot promptly.
        reap_completed_workers(
            &completion_rx,
            &mut workers,
            &mut active_connections,
            &mut overload_connections,
        );

        let kind = if active_connections < limits.max_active_connections() {
            active_connections += 1;
            ConcurrentWorkerKind::Admitted
        } else if overload_connections < max_overload_connections {
            // A full service-worker pool still needs a framed overload for a
            // decodable request, but decoding cannot run in this acceptor or
            // a partial frame could block every future connection. This
            // separately tracked, stop-aware lane remains finite.
            overload_connections += 1;
            ConcurrentWorkerKind::Overload
        } else {
            // Every bounded overload decoder is occupied by slow input. Close
            // before decode so no decoded request is dropped, while keeping
            // the acceptor available for later admitted work.
            continue;
        };

        let worker_id = next_worker_id;
        next_worker_id = next_worker_id.wrapping_add(1);
        let worker_dispatch = dispatch.clone();
        let worker_completion = completion_tx.clone();
        workers.insert(
            worker_id,
            ConcurrentWorker {
                kind,
                handle: thread::spawn(move || {
                    match kind {
                        ConcurrentWorkerKind::Admitted => {
                            let _ = serve_concurrent_connected_request(pipe, worker_dispatch);
                        }
                        ConcurrentWorkerKind::Overload => {
                            let _ = serve_overloaded_connected_request(&pipe);
                        }
                    }
                    let _ = worker_completion.send(WorkerCompletion { id: worker_id });
                }),
            },
        );
    }

    stop.signal();
    drop(completion_tx);
    for (_, worker) in std::mem::take(&mut workers) {
        let _ = worker.handle.join();
    }
    Ok(())
}

#[cfg(windows)]
fn reap_completed_workers(
    completion_rx: &Receiver<WorkerCompletion>,
    workers: &mut BTreeMap<usize, ConcurrentWorker>,
    active_connections: &mut usize,
    overload_connections: &mut usize,
) {
    while let Ok(completion) = completion_rx.try_recv() {
        if let Some(worker) = workers.remove(&completion.id) {
            let _ = worker.handle.join();
            match worker.kind {
                ConcurrentWorkerKind::Admitted => {
                    *active_connections = active_connections.saturating_sub(1);
                }
                ConcurrentWorkerKind::Overload => {
                    *overload_connections = overload_connections.saturating_sub(1);
                }
            }
        }
    }
}

#[cfg(windows)]
fn serve_concurrent_connected_request(
    pipe: PipeHandle,
    dispatch: SyncSender<DispatchItem>,
) -> Result<(), PipeTransportError> {
    let DecodedConnectedEnvelope::Request(request) = decode_connected_request(&pipe)? else {
        return Err(PipeTransportError::new(
            PipeTransportErrorCode::IpcDecodeFailed,
            "server expected request envelope",
        ));
    };
    let request_id = request.request_id;
    let (reply, reply_rx) = mpsc::sync_channel(1);
    let (delivered, delivered_rx) = mpsc::sync_channel(1);
    let item = DispatchItem {
        request_id,
        client_sid: request.client_sid,
        client_is_admin: request.client_is_admin,
        request: request.request,
        reply,
        delivered: delivered_rx,
    };

    match dispatch.try_send(item) {
        Ok(()) => {
            #[cfg(all(windows, feature = "test-dispatch-barrier"))]
            signal_test_cancel_queue_admission(request_id);
            match reply_rx.recv() {
                Ok(response) => {
                    let result = write_concurrent_response(&pipe, request_id, response);
                    let _ = delivered.send(());
                    result
                }
                Err(_) => Err(PipeTransportError::new(
                    PipeTransportErrorCode::Stopped,
                    "dispatcher stopped before replying to a named-pipe request",
                )),
            }
        }
        Err(TrySendError::Full(item)) => {
            write_concurrent_response(&pipe, item.request_id, overloaded_response())
        }
        Err(TrySendError::Disconnected(_)) => Err(PipeTransportError::new(
            PipeTransportErrorCode::Stopped,
            "dispatcher stopped before accepting a named-pipe request",
        )),
    }
}

#[cfg(windows)]
fn serve_overloaded_connected_request(pipe: &PipeHandle) -> Result<(), PipeTransportError> {
    let DecodedConnectedEnvelope::Request(request) = decode_connected_request(pipe)? else {
        return Err(PipeTransportError::new(
            PipeTransportErrorCode::IpcDecodeFailed,
            "server expected request envelope",
        ));
    };
    write_concurrent_response(pipe, request.request_id, overloaded_response())
}

#[cfg(windows)]
fn overloaded_response() -> IpcResponse {
    IpcResponse::Error {
        code: IpcErrorCode::Overloaded,
        message: "service is temporarily at capacity".to_owned(),
    }
}

#[cfg(windows)]
fn write_concurrent_response(
    pipe: &PipeHandle,
    request_id: RequestId,
    response: IpcResponse,
) -> Result<(), PipeTransportError> {
    // The framed WriteFile path is overlapped and waits on StopSignal, so it is
    // interruptible. Do not call FlushFileBuffers here: it synchronously waits
    // for client consumption and has an unavoidable pre-cancellation race.
    // Returning drops the worker/overload pipe handle, which closes this
    // one-request connection after the completed framed write without the
    // DisconnectNamedPipe unread-buffer discard behavior.
    pipe.write_frame(&IpcEnvelope::response(request_id, response).encode())
}

#[cfg(windows)]
fn accept_connected_concurrent_pipe(
    pipe_name: &NamedPipeName,
    stop: &StopSignal,
) -> Result<ConcurrentAccept, PipeTransportError> {
    // PIPE_UNLIMITED_INSTANCES is 255. The transport's active counter is the
    // actual admission bound; the listener must remain available to send a
    // framed overload response while workers hold their own instances.
    const PIPE_UNLIMITED_INSTANCES: u32 = 255;
    let pipe = PipeHandle::create_server_overlapped(pipe_name, stop, PIPE_UNLIMITED_INSTANCES)?;
    let connect_event = OwnedEventHandle::new_manual_reset()?;
    let mut overlapped = pipe_sys::Overlapped {
        internal: 0,
        internal_high: 0,
        offset: 0,
        offset_high: 0,
        h_event: connect_event.raw,
    };
    let mut connected = unsafe {
        pipe_sys::ConnectNamedPipe(
            pipe.raw,
            (&mut overlapped as *mut pipe_sys::Overlapped).cast::<c_void>(),
        )
    } != 0;
    if !connected {
        match unsafe { pipe_sys::GetLastError() } {
            pipe_sys::ERROR_PIPE_CONNECTED => connected = true,
            pipe_sys::ERROR_IO_PENDING => {}
            error => {
                return Err(PipeTransportError {
                    code: PipeTransportErrorCode::Win32,
                    message: "ConnectNamedPipe".to_owned(),
                    win32_code: Some(error),
                });
            }
        }
    }
    if !connected {
        let handles = [stop.raw_handle(), connect_event.raw];
        let wait = unsafe { pipe_sys::WaitForMultipleObjects(2, handles.as_ptr(), 0, 50) };
        if wait == pipe_sys::WAIT_OBJECT_0 {
            let _ = cancel_pending_overlapped(&pipe, &mut overlapped);
            return Ok(ConcurrentAccept::Stopped);
        }
        if wait == pipe_sys::WAIT_TIMEOUT {
            #[cfg(all(windows, feature = "test-dispatch-barrier"))]
            let cancellation_failed = inject_accept_cancellation_failure(pipe_name);
            #[cfg(not(all(windows, feature = "test-dispatch-barrier")))]
            let cancellation_failed = false;
            if drain_pending_overlapped(&pipe, &mut overlapped, !cancellation_failed) {
                return Ok(ConcurrentAccept::Connected(pipe));
            }
            return Ok(ConcurrentAccept::TimedOut);
        }
        if wait != pipe_sys::WAIT_OBJECT_0 + 1 {
            let error = unsafe { pipe_sys::GetLastError() };
            let _ = cancel_pending_overlapped(&pipe, &mut overlapped);
            return Err(PipeTransportError {
                code: PipeTransportErrorCode::Win32,
                message: "WaitForMultipleObjects".to_owned(),
                win32_code: Some(error),
            });
        }
        let mut transferred = 0_u32;
        let completed = unsafe {
            pipe_sys::GetOverlappedResult(
                pipe.raw,
                (&mut overlapped as *mut pipe_sys::Overlapped).cast::<c_void>(),
                &mut transferred,
                0,
            )
        } != 0;
        if !completed {
            return Err(PipeTransportError::win32("GetOverlappedResult"));
        }
    }
    Ok(ConcurrentAccept::Connected(pipe))
}

/// Cancels an in-flight overlapped operation on `pipe` and drains its
/// completion so the kernel releases the caller's OVERLAPPED structure.
///
/// Cancellation is best effort, but completion is mandatory before this
/// function returns: the kernel may still reference `overlapped` and its
/// event even when `CancelIo` races a successful connection or fails.
#[cfg(windows)]
fn cancel_pending_overlapped(pipe: &PipeHandle, overlapped: &mut pipe_sys::Overlapped) -> bool {
    drain_pending_overlapped(pipe, overlapped, true)
}

/// Drives a pending operation to completion after optionally requesting
/// cancellation. `request_cancellation` is false only for the scoped
/// feature-gated regression hook that simulates a failed `CancelIo`.
#[cfg(windows)]
fn drain_pending_overlapped(
    pipe: &PipeHandle,
    overlapped: &mut pipe_sys::Overlapped,
    request_cancellation: bool,
) -> bool {
    // SAFETY: `pipe.raw` is a live handle and `overlapped` is the structure
    // passed to the pending operation. GetOverlappedResult with bWait = TRUE
    // blocks until that operation is no longer pending. A false result still
    // means cancellation or I/O failure completed; true means I/O succeeded.
    unsafe {
        let _ = if request_cancellation {
            pipe_sys::CancelIo(pipe.raw) != 0
        } else {
            false
        };
        let mut transferred = 0_u32;
        pipe_sys::GetOverlappedResult(
            pipe.raw,
            (overlapped as *mut pipe_sys::Overlapped).cast::<c_void>(),
            &mut transferred,
            1,
        ) != 0
    }
}

#[cfg(windows)]
fn send_request_platform(
    pipe_name: &NamedPipeName,
    identity: ClientIdentity,
    request: IpcRequest,
) -> Result<IpcResponse, PipeTransportError> {
    let pipe = PipeHandle::connect_client(pipe_name)?;
    pipe.write_frame(
        &IpcEnvelope::request(DEFAULT_TRANSPORT_REQUEST_ID, identity, request).encode(),
    )?;
    let response_bytes = pipe.read_frame()?;
    let response_envelope = IpcEnvelope::decode(&response_bytes).map_err(|error| {
        PipeTransportError::new(
            PipeTransportErrorCode::IpcDecodeFailed,
            format!("IPC response decode failed: {:?}", error.code()),
        )
    })?;
    match response_envelope.payload() {
        IpcPayload::Response(response) => Ok(response.clone()),
        IpcPayload::Request(_) => Err(PipeTransportError::new(
            PipeTransportErrorCode::IpcDecodeFailed,
            "client expected response envelope",
        )),
    }
}

#[cfg(windows)]
struct PipeHandle {
    raw: pipe_sys::Handle,
    /// Whether the handle was opened with FILE_FLAG_OVERLAPPED; reads and
    /// writes on such a handle must always pass an OVERLAPPED structure.
    overlapped: bool,
    /// Raw stop-event handle for interruptible overlapped I/O. When present,
    /// pending overlapped operations wait on (stop, io) instead of only the
    /// I/O event, so a stop signal can cancel an in-flight request. The
    /// handle is borrowed from a [`StopSignal`] that must outlive this
    /// `PipeHandle` (guaranteed by both serving runtimes, which join every
    /// worker before returning while holding `&StopSignal`).
    stop: Option<pipe_sys::Handle>,
}

// SAFETY: each PipeHandle uniquely owns its Win32 pipe handle and moves it to
// at most one worker. Its optional stop-event handle is borrowed only from the
// caller's StopSignal, which the sequential runtime holds for its loop and the
// concurrent runtime holds until all worker joins complete. No PipeHandle is
// shared between threads, and Drop closes the owned raw handle exactly once.
#[cfg(windows)]
unsafe impl Send for PipeHandle {}

#[cfg(windows)]
impl PipeHandle {
    fn create_server(pipe_name: &NamedPipeName) -> Result<Self, PipeTransportError> {
        Self::create_server_with_open_mode(pipe_name, pipe_sys::PIPE_ACCESS_DUPLEX, false, None, 1)
    }

    fn create_server_overlapped(
        pipe_name: &NamedPipeName,
        stop: &StopSignal,
        max_instances: u32,
    ) -> Result<Self, PipeTransportError> {
        Self::create_server_with_open_mode(
            pipe_name,
            pipe_sys::PIPE_ACCESS_DUPLEX | pipe_sys::FILE_FLAG_OVERLAPPED,
            true,
            Some(stop.raw_handle()),
            max_instances,
        )
    }

    fn create_server_with_open_mode(
        pipe_name: &NamedPipeName,
        open_mode: u32,
        overlapped: bool,
        stop: Option<pipe_sys::Handle>,
        max_instances: u32,
    ) -> Result<Self, PipeTransportError> {
        let wide_name = pipe_name.to_wide_null();
        let mut security = WindowsSecurityDescriptor::from_sddl(
            PipeSecurityDescriptor::default_local_service().sddl(),
        )?;
        let raw = unsafe {
            pipe_sys::CreateNamedPipeW(
                wide_name.as_ptr(),
                open_mode,
                pipe_sys::PIPE_TYPE_BYTE
                    | pipe_sys::PIPE_READMODE_BYTE
                    | pipe_sys::PIPE_WAIT
                    | pipe_sys::PIPE_REJECT_REMOTE_CLIENTS,
                max_instances,
                (PipeFrame::MAX_PAYLOAD_BYTES + 4) as u32,
                (PipeFrame::MAX_PAYLOAD_BYTES + 4) as u32,
                5000,
                security.attributes_mut(),
            )
        };
        if raw == pipe_sys::INVALID_HANDLE_VALUE {
            return Err(PipeTransportError::win32("CreateNamedPipeW"));
        }
        Ok(Self {
            raw,
            overlapped,
            stop,
        })
    }

    fn connect_client(pipe_name: &NamedPipeName) -> Result<Self, PipeTransportError> {
        let wide_name = pipe_name.to_wide_null();
        let mut last_error = None;
        for _ in 0..100 {
            let raw = unsafe {
                pipe_sys::CreateFileW(
                    wide_name.as_ptr(),
                    pipe_sys::GENERIC_READ | pipe_sys::GENERIC_WRITE,
                    0,
                    null_mut(),
                    pipe_sys::OPEN_EXISTING,
                    // Cap server-side impersonation of this client at
                    // identification level: the server's SID capture and
                    // Administrators membership check still work, but a
                    // process squatting the pipe name cannot act with the
                    // client's token.
                    pipe_sys::SECURITY_SQOS_PRESENT | pipe_sys::SECURITY_SQOS_IDENTIFICATION,
                    null_mut(),
                )
            };
            if raw != pipe_sys::INVALID_HANDLE_VALUE {
                return Ok(Self {
                    raw,
                    overlapped: false,
                    stop: None,
                });
            }
            last_error = Some(unsafe { pipe_sys::GetLastError() });
            thread::sleep(Duration::from_millis(10));
        }
        Err(PipeTransportError {
            code: PipeTransportErrorCode::Win32,
            message: "CreateFileW".to_owned(),
            win32_code: last_error,
        })
    }

    fn connect(&self) -> Result<(), PipeTransportError> {
        let connected = unsafe { pipe_sys::ConnectNamedPipe(self.raw, null_mut()) } != 0;
        if connected {
            return Ok(());
        }
        let error = unsafe { pipe_sys::GetLastError() };
        if error == pipe_sys::ERROR_PIPE_CONNECTED {
            Ok(())
        } else {
            Err(PipeTransportError {
                code: PipeTransportErrorCode::Win32,
                message: "ConnectNamedPipe".to_owned(),
                win32_code: Some(error),
            })
        }
    }

    fn capture_client_identity(&self) -> Result<CapturedClientIdentity, PipeTransportError> {
        let impersonated = unsafe { pipe_sys::ImpersonateNamedPipeClient(self.raw) } != 0;
        if !impersonated {
            return Err(PipeTransportError::new(
                PipeTransportErrorCode::IdentityCaptureFailed,
                format!(
                    "ImpersonateNamedPipeClient failed with Win32 error {}",
                    unsafe { pipe_sys::GetLastError() }
                ),
            ));
        }
        let _revert = RevertToSelfGuard;

        let mut token = null_mut();
        let opened = unsafe {
            pipe_sys::OpenThreadToken(
                pipe_sys::GetCurrentThread(),
                pipe_sys::TOKEN_QUERY,
                1,
                &mut token,
            )
        } != 0;
        if !opened {
            return Err(PipeTransportError::new(
                PipeTransportErrorCode::IdentityCaptureFailed,
                format!("OpenThreadToken failed with Win32 error {}", unsafe {
                    pipe_sys::GetLastError()
                }),
            ));
        }
        let token = TokenHandle { raw: token };

        let sid = token.user_sid_string()?;
        let is_admin = token.is_administrators_member();
        Ok(CapturedClientIdentity { sid, is_admin })
    }

    fn disconnect(&self) -> Result<(), PipeTransportError> {
        let disconnected = unsafe { pipe_sys::DisconnectNamedPipe(self.raw) } != 0;
        if disconnected {
            Ok(())
        } else {
            Err(PipeTransportError::win32("DisconnectNamedPipe"))
        }
    }

    fn flush(&self) -> Result<(), PipeTransportError> {
        let flushed = unsafe { pipe_sys::FlushFileBuffers(self.raw) } != 0;
        if flushed {
            Ok(())
        } else {
            Err(PipeTransportError::win32("FlushFileBuffers"))
        }
    }

    fn write_frame(&self, payload: &[u8]) -> Result<(), PipeTransportError> {
        let frame = PipeFrame::encode(payload)?;
        self.write_all(&frame)
    }

    fn read_frame(&self) -> Result<Vec<u8>, PipeTransportError> {
        let mut raw_len = [0_u8; 4];
        self.read_exact(&mut raw_len)?;
        let payload_len = u32::from_le_bytes(raw_len) as usize;
        if payload_len > PipeFrame::MAX_PAYLOAD_BYTES {
            return Err(PipeTransportError::new(
                PipeTransportErrorCode::FrameTooLarge,
                "pipe frame payload exceeds maximum size",
            ));
        }
        let mut payload = vec![0_u8; payload_len];
        self.read_exact(&mut payload)?;
        Ok(payload)
    }

    fn write_all(&self, mut bytes: &[u8]) -> Result<(), PipeTransportError> {
        if self.overlapped {
            return self.overlapped_write(bytes);
        }
        while !bytes.is_empty() {
            let chunk_len = bytes.len().min(u32::MAX as usize);
            let mut written = 0_u32;
            let ok = unsafe {
                pipe_sys::WriteFile(
                    self.raw,
                    bytes.as_ptr().cast::<c_void>(),
                    chunk_len as u32,
                    &mut written,
                    null_mut(),
                )
            } != 0;
            if !ok {
                return Err(PipeTransportError::win32("WriteFile"));
            }
            if written == 0 {
                return Err(PipeTransportError::new(
                    PipeTransportErrorCode::TruncatedFrame,
                    "WriteFile wrote zero bytes",
                ));
            }
            bytes = &bytes[written as usize..];
        }
        Ok(())
    }

    fn read_exact(&self, mut bytes: &mut [u8]) -> Result<(), PipeTransportError> {
        if self.overlapped {
            return self.overlapped_read(bytes);
        }
        while !bytes.is_empty() {
            let chunk_len = bytes.len().min(u32::MAX as usize);
            let mut read = 0_u32;
            let ok = unsafe {
                pipe_sys::ReadFile(
                    self.raw,
                    bytes.as_mut_ptr().cast::<c_void>(),
                    chunk_len as u32,
                    &mut read,
                    null_mut(),
                )
            } != 0;
            if !ok {
                return Err(PipeTransportError::win32("ReadFile"));
            }
            if read == 0 {
                return Err(PipeTransportError::new(
                    PipeTransportErrorCode::TruncatedFrame,
                    "ReadFile returned zero bytes",
                ));
            }
            let (_, remaining) = bytes.split_at_mut(read as usize);
            bytes = remaining;
        }
        Ok(())
    }

    /// Write path for FILE_FLAG_OVERLAPPED handles: every WriteFile call
    /// passes a per-call OVERLAPPED with its own manual-reset event and the
    /// result is collected through GetOverlappedResult with bWait = TRUE.
    fn overlapped_write(&self, mut bytes: &[u8]) -> Result<(), PipeTransportError> {
        while !bytes.is_empty() {
            let chunk_len = bytes.len().min(u32::MAX as usize);
            let event = OwnedEventHandle::new_manual_reset()?;
            let mut overlapped = pipe_sys::Overlapped {
                internal: 0,
                internal_high: 0,
                offset: 0,
                offset_high: 0,
                h_event: event.raw,
            };
            // SAFETY: buffer, OVERLAPPED, and event all outlive the
            // operation, which is always driven to completion (or drained on
            // failure) by `complete_overlapped("WriteFile")` before they
            // drop. lpNumberOfBytesWritten is NULL as recommended for
            // overlapped WriteFile; the count comes from GetOverlappedResult.
            let ok = unsafe {
                pipe_sys::WriteFile(
                    self.raw,
                    bytes.as_ptr().cast::<c_void>(),
                    chunk_len as u32,
                    null_mut(),
                    (&mut overlapped as *mut pipe_sys::Overlapped).cast::<c_void>(),
                )
            } != 0;
            let written = self.complete_overlapped(ok, &mut overlapped, "WriteFile")?;
            if written == 0 {
                return Err(PipeTransportError::new(
                    PipeTransportErrorCode::TruncatedFrame,
                    "WriteFile wrote zero bytes",
                ));
            }
            bytes = &bytes[written as usize..];
        }
        Ok(())
    }

    /// Read path for FILE_FLAG_OVERLAPPED handles; mirrors `read_exact` but
    /// with per-call OVERLAPPED completion, as required for such handles.
    fn overlapped_read(&self, mut bytes: &mut [u8]) -> Result<(), PipeTransportError> {
        while !bytes.is_empty() {
            let chunk_len = bytes.len().min(u32::MAX as usize);
            let event = OwnedEventHandle::new_manual_reset()?;
            let mut overlapped = pipe_sys::Overlapped {
                internal: 0,
                internal_high: 0,
                offset: 0,
                offset_high: 0,
                h_event: event.raw,
            };
            // SAFETY: buffer, OVERLAPPED, and event all outlive the
            // operation, which is always driven to completion (or drained on
            // failure) by `complete_overlapped("ReadFile")` before they
            // drop. lpNumberOfBytesRead is NULL as recommended for
            // overlapped ReadFile; the count comes from GetOverlappedResult.
            let ok = unsafe {
                pipe_sys::ReadFile(
                    self.raw,
                    bytes.as_mut_ptr().cast::<c_void>(),
                    chunk_len as u32,
                    null_mut(),
                    (&mut overlapped as *mut pipe_sys::Overlapped).cast::<c_void>(),
                )
            } != 0;
            let read = self.complete_overlapped(ok, &mut overlapped, "ReadFile")?;
            if read == 0 {
                return Err(PipeTransportError::new(
                    PipeTransportErrorCode::TruncatedFrame,
                    "ReadFile returned zero bytes",
                ));
            }
            let (_, remaining) = bytes.split_at_mut(read as usize);
            bytes = remaining;
        }
        Ok(())
    }

    /// Drives one overlapped ReadFile/WriteFile call to completion and
    /// returns the transferred byte count. `started_ok` is the call's raw
    /// return; a zero return with anything other than ERROR_IO_PENDING is an
    /// immediate failure with no pending I/O to drain.
    ///
    /// When a stop handle is attached (`create_server_overlapped`), a pending
    /// operation waits on (stop_event, io_event); a stop signal cancels the
    /// in-flight I/O, drains its completion, and reports
    /// [`PipeTransportErrorCode::Stopped`] so the serve loop can exit
    /// cleanly.
    fn complete_overlapped(
        &self,
        started_ok: bool,
        overlapped: &mut pipe_sys::Overlapped,
        operation: &'static str,
    ) -> Result<u32, PipeTransportError> {
        if !started_ok {
            let error = unsafe { pipe_sys::GetLastError() };
            if error != pipe_sys::ERROR_IO_PENDING {
                return Err(PipeTransportError {
                    code: PipeTransportErrorCode::Win32,
                    message: operation.to_owned(),
                    win32_code: Some(error),
                });
            }
            if let Some(stop) = self.stop {
                let handles = [stop, overlapped.h_event];
                // SAFETY: both handles are live events (the stop signal
                // outlives this pipe handle, the I/O event outlives the
                // operation); waiting on any-of-two with INFINITE is the
                // documented WaitForMultipleObjects usage.
                let wait = unsafe {
                    pipe_sys::WaitForMultipleObjects(2, handles.as_ptr(), 0, pipe_sys::INFINITE)
                };
                if wait == pipe_sys::WAIT_OBJECT_0 {
                    cancel_pending_overlapped(self, overlapped);
                    return Err(PipeTransportError::new(
                        PipeTransportErrorCode::Stopped,
                        format!("stop signal interrupted {operation}"),
                    ));
                } else if wait != pipe_sys::WAIT_OBJECT_0 + 1 {
                    // Capture the wait failure before cancellation clobbers
                    // the thread's last error.
                    let error = unsafe { pipe_sys::GetLastError() };
                    cancel_pending_overlapped(self, overlapped);
                    return Err(PipeTransportError {
                        code: PipeTransportErrorCode::Win32,
                        message: format!("WaitForMultipleObjects ({operation})"),
                        win32_code: Some(error),
                    });
                }
            }
        }
        let mut transferred = 0_u32;
        // SAFETY: `overlapped` is the structure passed to the operation on
        // `self.raw`; bWait = TRUE blocks until the operation completes so
        // the kernel is done with the structure when this returns.
        let completed = unsafe {
            pipe_sys::GetOverlappedResult(
                self.raw,
                (overlapped as *mut pipe_sys::Overlapped).cast::<c_void>(),
                &mut transferred,
                1,
            )
        } != 0;
        if !completed {
            let error = unsafe { pipe_sys::GetLastError() };
            return Err(PipeTransportError {
                code: PipeTransportErrorCode::Win32,
                message: format!("GetOverlappedResult ({operation})"),
                win32_code: Some(error),
            });
        }
        Ok(transferred)
    }
}

/// Client identity captured by the transport from the connecting client's
/// impersonation token: the user SID in canonical `ConvertSidToStringSidW`
/// string form, plus whether that token holds BUILTIN\Administrators
/// membership.
#[cfg(windows)]
struct CapturedClientIdentity {
    sid: String,
    is_admin: bool,
}

#[cfg(windows)]
struct RevertToSelfGuard;

#[cfg(windows)]
impl Drop for RevertToSelfGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = pipe_sys::RevertToSelf();
        }
    }
}

#[cfg(windows)]
struct WindowsSecurityDescriptor {
    descriptor: *mut c_void,
    attributes: pipe_sys::SecurityAttributes,
}

#[cfg(windows)]
impl WindowsSecurityDescriptor {
    fn from_sddl(sddl: &str) -> Result<Self, PipeTransportError> {
        let wide_sddl = sddl.encode_utf16().chain([0]).collect::<Vec<_>>();
        let mut descriptor = null_mut();
        let converted = unsafe {
            pipe_sys::ConvertStringSecurityDescriptorToSecurityDescriptorW(
                wide_sddl.as_ptr(),
                pipe_sys::SDDL_REVISION_1,
                &mut descriptor,
                null_mut(),
            )
        } != 0;
        if !converted {
            return Err(PipeTransportError::new(
                PipeTransportErrorCode::InvalidSecurityDescriptor,
                format!(
                    "ConvertStringSecurityDescriptorToSecurityDescriptorW failed with Win32 error {}",
                    unsafe { pipe_sys::GetLastError() }
                ),
            ));
        }
        Ok(Self {
            descriptor,
            attributes: pipe_sys::SecurityAttributes {
                length: std::mem::size_of::<pipe_sys::SecurityAttributes>() as u32,
                security_descriptor: descriptor,
                inherit_handle: 0,
            },
        })
    }

    fn attributes_mut(&mut self) -> *mut c_void {
        (&mut self.attributes as *mut pipe_sys::SecurityAttributes).cast::<c_void>()
    }
}

#[cfg(windows)]
impl Drop for WindowsSecurityDescriptor {
    fn drop(&mut self) {
        unsafe {
            let _ = pipe_sys::LocalFree(self.descriptor);
        }
    }
}

#[cfg(windows)]
struct TokenHandle {
    raw: pipe_sys::Handle,
}

#[cfg(windows)]
impl TokenHandle {
    fn user_sid_string(&self) -> Result<String, PipeTransportError> {
        let mut required = 0_u32;
        unsafe {
            let _ = pipe_sys::GetTokenInformation(
                self.raw,
                pipe_sys::TOKEN_USER_CLASS,
                null_mut(),
                0,
                &mut required,
            );
        }
        if required == 0 {
            return Err(PipeTransportError::new(
                PipeTransportErrorCode::IdentityCaptureFailed,
                format!(
                    "GetTokenInformation size query failed with Win32 error {}",
                    unsafe { pipe_sys::GetLastError() }
                ),
            ));
        }

        let mut buffer = vec![0_u8; required as usize];
        let loaded = unsafe {
            pipe_sys::GetTokenInformation(
                self.raw,
                pipe_sys::TOKEN_USER_CLASS,
                buffer.as_mut_ptr().cast::<c_void>(),
                required,
                &mut required,
            )
        } != 0;
        if !loaded {
            return Err(PipeTransportError::new(
                PipeTransportErrorCode::IdentityCaptureFailed,
                format!("GetTokenInformation failed with Win32 error {}", unsafe {
                    pipe_sys::GetLastError()
                }),
            ));
        }

        let token_user =
            unsafe { std::ptr::read_unaligned(buffer.as_ptr().cast::<pipe_sys::TokenUser>()) };
        sid_to_string(token_user.user.sid)
    }

    /// Whether this token holds BUILTIN\Administrators membership.
    ///
    /// The token handle is passed to `CheckTokenMembership` explicitly
    /// rather than as NULL (which would use the calling thread's current
    /// token): being explicit ties the check to the exact impersonation
    /// token whose user SID was captured, so a UAC-filtered admin token
    /// correctly reports non-membership regardless of the caller's own
    /// impersonation state.
    ///
    /// Every failure path — building the well-known Administrators SID or
    /// the membership check itself — fails closed to `false` instead of
    /// erroring the request: a failed check can only deny authorization,
    /// never grant it. That silent fail-closed behavior is deliberate; a
    /// membership-check failure must degrade to denial, not abort the
    /// request.
    ///
    /// The handle must be an impersonation token: `CheckTokenMembership`
    /// fails on a primary token opened with `TOKEN_QUERY` alone, which this
    /// method then reports as `false` even for a genuinely elevated process.
    /// Duplicate a primary token to an identification-level impersonation
    /// token first (see `current_process_is_admin`).
    fn is_administrators_member(&self) -> bool {
        let Ok(admin_sid) = AdministratorsGroupSid::allocate() else {
            return false;
        };
        let mut is_member = 0_i32;
        // SAFETY: `self.raw` is a live impersonation token opened with
        // TOKEN_QUERY, `admin_sid.raw` is a live SID owned by the RAII
        // wrapper, and `is_member` is a valid BOOL out-parameter; this is
        // the documented CheckTokenMembership usage.
        let checked =
            unsafe { pipe_sys::CheckTokenMembership(self.raw, admin_sid.raw, &mut is_member) } != 0;
        checked && is_member != 0
    }
}

/// Private RAII wrapper owning the well-known BUILTIN\Administrators SID
/// (S-1-5-32-544) allocated by `AllocateAndInitializeSid`, releasing it with
/// `FreeSid` on drop.
#[cfg(windows)]
struct AdministratorsGroupSid {
    raw: *mut c_void,
}

#[cfg(windows)]
impl AdministratorsGroupSid {
    fn allocate() -> Result<Self, PipeTransportError> {
        let mut authority = pipe_sys::SidIdentifierAuthority {
            value: pipe_sys::SECURITY_NT_AUTHORITY,
        };
        let mut raw = null_mut();
        // SAFETY: documented AllocateAndInitializeSid usage building the
        // well-known BUILTIN\Administrators SID from the NT authority with
        // two sub-authorities (builtin domain RID, Administrators alias
        // RID); the allocation is released by FreeSid on drop.
        let allocated = unsafe {
            pipe_sys::AllocateAndInitializeSid(
                &mut authority,
                2,
                pipe_sys::SECURITY_BUILTIN_DOMAIN_RID,
                pipe_sys::DOMAIN_ALIAS_RID_ADMINS,
                0,
                0,
                0,
                0,
                0,
                0,
                &mut raw,
            )
        } != 0;
        if !allocated {
            return Err(PipeTransportError::new(
                PipeTransportErrorCode::IdentityCaptureFailed,
                format!(
                    "AllocateAndInitializeSid failed with Win32 error {}",
                    unsafe { pipe_sys::GetLastError() }
                ),
            ));
        }
        Ok(Self { raw })
    }
}

#[cfg(windows)]
impl Drop for AdministratorsGroupSid {
    fn drop(&mut self) {
        unsafe {
            let _ = pipe_sys::FreeSid(self.raw);
        }
    }
}

/// Returns the current process token's user SID as a string.
///
/// The value is in the same canonical `ConvertSidToStringSidW` form the
/// transport captures from a connecting client's impersonation token, so it
/// satisfies the SID canonicalization invariant documented on
/// [`ShutdownPolicy::RequireOwnerSid`] and may be stored there directly.
#[cfg(windows)]
pub fn current_process_user_sid() -> Result<String, PipeTransportError> {
    let mut token = null_mut();
    // SAFETY: GetCurrentProcess returns a pseudo-handle that never needs
    // closing; OpenProcessToken with TOKEN_QUERY yields a real token handle
    // whose ownership passes to the RAII TokenHandle below.
    let opened = unsafe {
        pipe_sys::OpenProcessToken(
            pipe_sys::GetCurrentProcess(),
            pipe_sys::TOKEN_QUERY,
            &mut token,
        )
    } != 0;
    if !opened {
        return Err(PipeTransportError::new(
            PipeTransportErrorCode::IdentityCaptureFailed,
            format!("OpenProcessToken failed with Win32 error {}", unsafe {
                pipe_sys::GetLastError()
            }),
        ));
    }
    let token = TokenHandle { raw: token };
    token.user_sid_string()
}

/// Returns the current process token's user SID; the token-based SID capture
/// is only implemented on Windows.
#[cfg(not(windows))]
pub fn current_process_user_sid() -> Result<String, PipeTransportError> {
    Err(PipeTransportError::new(
        PipeTransportErrorCode::UnsupportedPlatform,
        "current_process_user_sid is only implemented on Windows",
    ))
}

/// Returns whether the current process token holds effective (enabled)
/// BUILTIN\Administrators membership.
///
/// The process (primary) token is duplicated to an identification-level
/// impersonation token first because `CheckTokenMembership` requires an
/// impersonation token. A UAC-filtered administrator token carries the
/// Administrators group as deny-only, so it reports `false` by design —
/// matching the transport's capture of a connecting client's membership.
#[cfg(windows)]
pub fn current_process_is_admin() -> Result<bool, PipeTransportError> {
    let mut token = null_mut();
    // SAFETY: GetCurrentProcess returns a pseudo-handle that never needs
    // closing; OpenProcessToken with TOKEN_QUERY | TOKEN_DUPLICATE yields a
    // real token handle whose ownership passes to the RAII TokenHandle.
    let opened = unsafe {
        pipe_sys::OpenProcessToken(
            pipe_sys::GetCurrentProcess(),
            pipe_sys::TOKEN_QUERY | pipe_sys::TOKEN_DUPLICATE,
            &mut token,
        )
    } != 0;
    if !opened {
        return Err(PipeTransportError::new(
            PipeTransportErrorCode::IdentityCaptureFailed,
            format!("OpenProcessToken failed with Win32 error {}", unsafe {
                pipe_sys::GetLastError()
            }),
        ));
    }
    let token = TokenHandle { raw: token };
    let mut duplicate = null_mut();
    // SAFETY: DuplicateToken produces an identification-level impersonation
    // token from the queried primary token; ownership of the new handle
    // passes to the RAII TokenHandle below.
    let duplicated = unsafe {
        pipe_sys::DuplicateToken(token.raw, pipe_sys::SECURITY_IDENTIFICATION, &mut duplicate)
    } != 0;
    if !duplicated {
        return Err(PipeTransportError::new(
            PipeTransportErrorCode::IdentityCaptureFailed,
            format!("DuplicateToken failed with Win32 error {}", unsafe {
                pipe_sys::GetLastError()
            }),
        ));
    }
    let duplicate = TokenHandle { raw: duplicate };
    Ok(duplicate.is_administrators_member())
}

/// Returns whether the current process holds administrator rights; the
/// token-based membership check is only implemented on Windows.
#[cfg(not(windows))]
pub fn current_process_is_admin() -> Result<bool, PipeTransportError> {
    Err(PipeTransportError::new(
        PipeTransportErrorCode::UnsupportedPlatform,
        "current_process_is_admin is only implemented on Windows",
    ))
}

#[cfg(windows)]
impl Drop for TokenHandle {
    fn drop(&mut self) {
        unsafe {
            let _ = pipe_sys::CloseHandle(self.raw);
        }
    }
}

#[cfg(windows)]
fn sid_to_string(sid: *mut c_void) -> Result<String, PipeTransportError> {
    let mut raw_string = null_mut();
    let converted = unsafe { pipe_sys::ConvertSidToStringSidW(sid, &mut raw_string) } != 0;
    if !converted {
        return Err(PipeTransportError::new(
            PipeTransportErrorCode::IdentityCaptureFailed,
            format!(
                "ConvertSidToStringSidW failed with Win32 error {}",
                unsafe { pipe_sys::GetLastError() }
            ),
        ));
    }
    let sid_string = unsafe {
        let mut len = 0_usize;
        while *raw_string.add(len) != 0 {
            len += 1;
        }
        let wide = std::slice::from_raw_parts(raw_string, len);
        String::from_utf16_lossy(wide)
    };
    unsafe {
        let _ = pipe_sys::LocalFree(raw_string.cast::<c_void>());
    }
    Ok(sid_string)
}

#[cfg(windows)]
impl Drop for PipeHandle {
    fn drop(&mut self) {
        unsafe {
            let _ = pipe_sys::CloseHandle(self.raw);
        }
    }
}

#[cfg(windows)]
mod pipe_sys {
    use std::ffi::c_void;

    pub type Handle = *mut c_void;
    pub const INVALID_HANDLE_VALUE: Handle = -1_isize as Handle;
    pub const GENERIC_READ: u32 = 0x8000_0000;
    pub const GENERIC_WRITE: u32 = 0x4000_0000;
    pub const OPEN_EXISTING: u32 = 3;
    /// CreateFileW flag enabling security quality-of-service handling.
    pub const SECURITY_SQOS_PRESENT: u32 = 0x0010_0000;
    /// CreateFileW SQOS flag capping server impersonation of this client at
    /// identification level (SecurityIdentification << 16).
    pub const SECURITY_SQOS_IDENTIFICATION: u32 = 0x0001_0000;
    pub const PIPE_ACCESS_DUPLEX: u32 = 0x0000_0003;
    pub const PIPE_TYPE_BYTE: u32 = 0x0000_0000;
    pub const PIPE_READMODE_BYTE: u32 = 0x0000_0000;
    pub const PIPE_WAIT: u32 = 0x0000_0000;
    pub const PIPE_REJECT_REMOTE_CLIENTS: u32 = 0x0000_0008;
    pub const ERROR_PIPE_CONNECTED: u32 = 535;
    pub const ERROR_IO_PENDING: u32 = 997;
    pub const FILE_FLAG_OVERLAPPED: u32 = 0x4000_0000;
    pub const WAIT_OBJECT_0: u32 = 0;
    pub const WAIT_TIMEOUT: u32 = 0x0000_0102;
    pub const INFINITE: u32 = 0xFFFF_FFFF;
    pub const TOKEN_QUERY: u32 = 0x0008;
    pub const TOKEN_DUPLICATE: u32 = 0x0002;
    /// SECURITY_IMPERSONATION_LEVEL value SecurityIdentification.
    pub const SECURITY_IDENTIFICATION: u32 = 1;
    pub const TOKEN_USER_CLASS: u32 = 1;
    pub const SDDL_REVISION_1: u32 = 1;
    /// SECURITY_NT_AUTHORITY identifier authority ({0,0,0,0,0,5}).
    pub const SECURITY_NT_AUTHORITY: [u8; 6] = [0, 0, 0, 0, 0, 5];
    pub const SECURITY_BUILTIN_DOMAIN_RID: u32 = 0x20;
    pub const DOMAIN_ALIAS_RID_ADMINS: u32 = 0x220;

    #[repr(C)]
    pub struct SecurityAttributes {
        pub length: u32,
        pub security_descriptor: *mut c_void,
        pub inherit_handle: i32,
    }

    /// Win32 OVERLAPPED structure for asynchronous I/O.
    #[repr(C)]
    pub struct Overlapped {
        pub internal: usize,
        pub internal_high: usize,
        pub offset: u32,
        pub offset_high: u32,
        pub h_event: Handle,
    }

    /// Win32 SID_IDENTIFIER_AUTHORITY structure.
    #[repr(C)]
    pub struct SidIdentifierAuthority {
        pub value: [u8; 6],
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct SidAndAttributes {
        pub sid: *mut c_void,
        pub attributes: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct TokenUser {
        pub user: SidAndAttributes,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub fn GetCurrentThread() -> Handle;
        pub fn GetCurrentProcess() -> Handle;
        pub fn CreateNamedPipeW(
            lpName: *const u16,
            dwOpenMode: u32,
            dwPipeMode: u32,
            nMaxInstances: u32,
            nOutBufferSize: u32,
            nInBufferSize: u32,
            nDefaultTimeOut: u32,
            lpSecurityAttributes: *mut c_void,
        ) -> Handle;
        pub fn ConnectNamedPipe(hNamedPipe: Handle, lpOverlapped: *mut c_void) -> i32;
        pub fn DisconnectNamedPipe(hNamedPipe: Handle) -> i32;
        pub fn CreateFileW(
            lpFileName: *const u16,
            dwDesiredAccess: u32,
            dwShareMode: u32,
            lpSecurityAttributes: *mut c_void,
            dwCreationDisposition: u32,
            dwFlagsAndAttributes: u32,
            hTemplateFile: Handle,
        ) -> Handle;
        pub fn ReadFile(
            hFile: Handle,
            lpBuffer: *mut c_void,
            nNumberOfBytesToRead: u32,
            lpNumberOfBytesRead: *mut u32,
            lpOverlapped: *mut c_void,
        ) -> i32;
        pub fn WriteFile(
            hFile: Handle,
            lpBuffer: *const c_void,
            nNumberOfBytesToWrite: u32,
            lpNumberOfBytesWritten: *mut u32,
            lpOverlapped: *mut c_void,
        ) -> i32;
        pub fn FlushFileBuffers(hFile: Handle) -> i32;
        pub fn CloseHandle(hObject: Handle) -> i32;
        pub fn GetLastError() -> u32;
        pub fn LocalFree(hMem: *mut c_void) -> *mut c_void;
        pub fn CreateEventW(
            lpEventAttributes: *mut c_void,
            bManualReset: i32,
            bInitialState: i32,
            lpName: *const u16,
        ) -> Handle;
        pub fn SetEvent(hEvent: Handle) -> i32;
        pub fn WaitForSingleObject(hHandle: Handle, dwMilliseconds: u32) -> u32;
        pub fn WaitForMultipleObjects(
            nCount: u32,
            lpHandles: *const Handle,
            bWaitAll: i32,
            dwMilliseconds: u32,
        ) -> u32;
        pub fn CancelIo(hFile: Handle) -> i32;
        pub fn GetOverlappedResult(
            hFile: Handle,
            lpOverlapped: *mut c_void,
            lpNumberOfBytesTransferred: *mut u32,
            bWait: i32,
        ) -> i32;
    }

    #[link(name = "advapi32")]
    unsafe extern "system" {
        pub fn ImpersonateNamedPipeClient(hNamedPipe: Handle) -> i32;
        pub fn RevertToSelf() -> i32;
        pub fn OpenThreadToken(
            ThreadHandle: Handle,
            DesiredAccess: u32,
            OpenAsSelf: i32,
            TokenHandle: *mut Handle,
        ) -> i32;
        pub fn OpenProcessToken(
            ProcessHandle: Handle,
            DesiredAccess: u32,
            TokenHandle: *mut Handle,
        ) -> i32;
        pub fn DuplicateToken(
            ExistingTokenHandle: Handle,
            ImpersonationLevel: u32,
            DuplicateTokenHandle: *mut Handle,
        ) -> i32;
        pub fn AllocateAndInitializeSid(
            pIdentifierAuthority: *mut SidIdentifierAuthority,
            nSubAuthorityCount: u8,
            nSubAuthority0: u32,
            nSubAuthority1: u32,
            nSubAuthority2: u32,
            nSubAuthority3: u32,
            nSubAuthority4: u32,
            nSubAuthority5: u32,
            nSubAuthority6: u32,
            nSubAuthority7: u32,
            pSid: *mut *mut c_void,
        ) -> i32;
        pub fn FreeSid(pSid: *mut c_void) -> *mut c_void;
        pub fn CheckTokenMembership(
            TokenHandle: Handle,
            SidToCheck: *mut c_void,
            IsMember: *mut i32,
        ) -> i32;
        pub fn GetTokenInformation(
            TokenHandle: Handle,
            TokenInformationClass: u32,
            TokenInformation: *mut c_void,
            TokenInformationLength: u32,
            ReturnLength: *mut u32,
        ) -> i32;
        pub fn ConvertSidToStringSidW(Sid: *mut c_void, StringSid: *mut *mut u16) -> i32;
        pub fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
            StringSecurityDescriptor: *const u16,
            StringSDRevision: u32,
            SecurityDescriptor: *mut *mut c_void,
            SecurityDescriptorSize: *mut u32,
        ) -> i32;
    }
}
