//! IPC protocol and service-core boundaries for FFinder.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
#[cfg(windows)]
use std::ffi::c_void;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
#[cfg(windows)]
use std::ptr::{null, null_mut};
use std::sync::Arc;
#[cfg(windows)]
use std::thread;
#[cfg(windows)]
use std::time::Duration;
#[cfg(windows)]
use std::time::Instant;

use ffinder_core_model::{ItemId, ItemKind, SnapshotGeneration};
use ffinder_folder_index::{
    ChangedPaths, FolderConfigStoreError, FolderRootConfig, FolderRootConfigStore, FolderRootId,
    FolderRootState as ScannedFolderRootState, FolderRule, FolderScanCancellation,
    FolderScanOptions, recheck_folders, recheck_paths, scan_folder_root_observed,
};
use ffinder_query_engine::{
    CancellationToken, FileTimes, FolderPatch, FolderRows, PageRequest, QueryEngine,
    SearchDocument, SearchResultRow, SearchResultSource, SortField, SortOrder, evaluate_query,
    evaluate_search, parse_query,
};
use ffinder_winfs_usn::{JournalPosition, changes_since, journal_position};

mod controls;
pub use controls::{IndexingAction, IndexingStatus};
mod health;
mod history;
pub use history::{FileChange, HistoryAction, HistoryPage};
mod indexing;

pub const FILE_PAGE_SIZE: usize = 100;
#[cfg(windows)]
mod work;

pub const CURRENT_PROTOCOL_VERSION: u8 = 9;
pub const MINIMUM_PROTOCOL_VERSION: u8 = 1;
pub const MAX_REQUEST_BYTES: usize = 64 * 1024;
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
        // Even an older host must be able to decode the version probe and
        // return UnsupportedVersion. Actual requests use the current schema.
        let version = if matches!(request, IpcRequest::Negotiate { .. }) {
            MINIMUM_PROTOCOL_VERSION
        } else {
            CURRENT_PROTOCOL_VERSION
        };
        Self {
            version,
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
        encode_payload(&mut output, &self.payload, self.version);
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
        let payload = decode_payload(&mut cursor, version)?;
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CacheAction {
    Status,
    Enable,
    Disable,
    Clear,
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
    Indexing(IndexingAction),
    FolderExclusions {
        id: String,
        /// None reads the rules, Some replaces them, including an empty list.
        exclusions: Option<Vec<String>>,
    },
    FolderSetup {
        paths: Vec<String>,
        exclusions: Vec<String>,
    },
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
    Cache(CacheAction),
    ChangeHistory(HistoryAction),
    Shutdown,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SearchRequest {
    pub query: String,
    pub page: PageSpec,
    pub cancellation_id: Option<String>,
    /// Older clients and services do not send or read this.
    pub sort: Option<SortOrder>,
    /// Paths that come first among the best matches, at most
    /// [`MAX_PREFERRED_PATHS`].
    pub preferred: Vec<String>,
}

pub const MAX_PREFERRED_PATHS: usize = 200;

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
    Indexing(IndexingStatus),
    FolderExclusions {
        id: String,
        exclusions: Vec<String>,
    },
    Negotiated {
        version: u8,
    },
    Status(StatusResponse),
    FilePage {
        generation: SnapshotGeneration,
        rows: Vec<SearchResultRow>,
        total: usize,
        scanning: bool,
        preview: bool,
    },
    Search {
        generation: SnapshotGeneration,
        rows: Vec<SearchResultRow>,
        next_offset: Option<usize>,
        /// The words that were used because the typed ones match nothing.
        corrected: Option<String>,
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
    Cancelled,
    Error {
        code: IpcErrorCode,
        message: String,
    },
    ChangeHistory(HistoryPage),
    CacheStatus {
        directory: String,
        enabled: bool,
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

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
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

    /// `Stale` alone says too little: a partly readable drive stays so for good.
    fn scan_pending(&self) -> bool {
        self.freshness == FolderRootFreshness::Stale
            && self.detail.as_deref().is_some_and(|detail| {
                detail.split(" | ").any(|part| {
                    matches!(
                        part,
                        "scanning" | "scan queued" | "configured; scan required"
                    ) || part.ends_with("; reconciliation required")
                })
            })
    }
}

/// Names the folders that are not fully scanned, so that an empty answer is
/// not read as "no such file".
#[must_use]
pub fn scan_notice<'a>(roots: impl IntoIterator<Item = &'a FolderRootStatus>) -> Option<String> {
    let paths: Vec<_> = roots
        .into_iter()
        .filter(|root| root.scan_pending())
        .map(|root| root.path.as_str())
        .collect();
    (!paths.is_empty()).then(|| {
        format!(
            "scan not finished for {}; matches there can be missing",
            paths.join(", ")
        )
    })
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
    history: RefCell<Option<history::Activity>>,
    state: ServiceState,
    limits: ServiceLimits,
    generation: RefCell<Option<SnapshotGeneration>>,
    query_engine: RefCell<Option<Arc<QueryEngine>>>,
    pending_scans: RefCell<VecDeque<String>>,
    pending_paths: RefCell<BTreeMap<String, ChangedPaths>>,
    pending_checks: RefCell<BTreeMap<String, Option<Duration>>>,
    indexing: Cell<IndexingStatus>,
    registrations: RefCell<BTreeMap<String, indexing::Registration>>,
    /// Folders whose watcher is known to report changes.
    watched: RefCell<BTreeSet<String>>,
    folder_roots: RefCell<Vec<FolderRootStatus>>,
    folder_root_config: Option<RefCell<ServiceFolderRootConfig>>,
    shutdown_policy: RefCell<ShutdownPolicy>,
    shutdown_requested: Cell<bool>,
}

struct ServiceFolderRootConfig {
    path: PathBuf,
    cache: Option<ffinder_index_store::folder_cache::FolderCache>,
    cache_error: bool,
    cache_owner: Option<std::sync::Weak<fs::File>>,
    persisted: std::collections::BTreeSet<String>,
    store: FolderRootConfigStore,
    pending_changes: BTreeMap<String, Option<PathBuf>>,
}

impl ServiceFolderRootConfig {
    fn publish(
        &mut self,
        id: &str,
        saved: indexing::Saved,
        engine: &QueryEngine,
    ) -> io::Result<()> {
        saved.file.publish()?;
        if let Some(key) = saved.main {
            engine.mark_saved(id, key);
            // It names the previous snapshot, so a restore ignores it anyway.
            if let Some(cache) = &self.cache {
                let _ = cache.discard_update(id);
            }
        }
        self.persisted.insert(id.to_owned());
        Ok(())
    }

    fn commit(
        &mut self,
        candidate: FolderRootConfigStore,
        changes: impl IntoIterator<Item = (String, Option<PathBuf>)>,
    ) -> Result<(), IpcResponse> {
        write_folder_root_config_file(&self.path, &candidate).map_err(|error| {
            IpcResponse::Error {
                code: IpcErrorCode::PermissionDenied,
                message: format!("folder root config write failed: {error}"),
            }
        })?;
        self.store = candidate;
        self.pending_changes.extend(changes);
        Ok(())
    }
}

struct SearchJob {
    engine: Arc<QueryEngine>,
    query: Option<ffinder_query_engine::ParsedQuery>,
    page: PageSpec,
    sort: Option<SortOrder>,
    preferred: Vec<String>,
    preview: Option<indexing::LivePreview>,
    scanning: bool,
}

impl SearchJob {
    fn run(self, token: &CancellationToken) -> IpcResponse {
        let page = PageRequest::new(self.page.offset, self.page.limit).sorted(self.sort);
        let Some(query) = self.query else {
            let generation = self.engine.generation();
            if let Some(preview) = self.preview
                && let Ok(view) = preview.lock()
                && view.count > 0
            {
                return IpcResponse::FilePage {
                    generation,
                    rows: view
                        .first
                        .iter()
                        .skip(self.page.offset)
                        .take(self.page.limit)
                        .map(SearchDocument::result_row)
                        .collect(),
                    total: view.count,
                    scanning: true,
                    preview: true,
                };
            }
            return match self.engine.browse_files(page, token) {
                Ok(rows) => IpcResponse::FilePage {
                    generation,
                    rows,
                    total: self.engine.file_count(),
                    scanning: self.scanning,
                    preview: false,
                },
                Err(_) => cancelled_search(),
            };
        };
        // Scripts ask for no order and get exactly what they typed.
        let found = if self.sort.is_some() {
            evaluate_search(&self.engine, &query, page, &self.preferred, token)
        } else {
            evaluate_query(&self.engine, &query, page, token).map(|page| (page, None))
        };
        match found {
            Ok((page, corrected)) => IpcResponse::Search {
                generation: page.generation(),
                rows: page.rows().to_vec(),
                next_offset: page.next_offset(),
                corrected,
            },
            Err(_) => cancelled_search(),
        }
    }
}

fn cancelled_search() -> IpcResponse {
    IpcResponse::Error {
        code: IpcErrorCode::SearchCancelled,
        message: "search was cancelled".into(),
    }
}

fn cancellation_not_found() -> IpcResponse {
    IpcResponse::Error {
        code: IpcErrorCode::CancellationNotFound,
        message: "cancellation id is not registered".into(),
    }
}

const LOCATIONS_OVERLAP: &str =
    "Locations overlap. Select a drive or its folders, and check existing locations.";

/// Overlapping locations would list and count the same files twice.
fn locations_overlap(one: &str, other: &str) -> bool {
    let [one, other] = [one, other].map(|path| PathBuf::from(path.to_lowercase()));
    one.starts_with(&other) || other.starts_with(&one)
}

impl ServiceCore {
    #[must_use]
    pub fn new(state: ServiceState) -> Self {
        Self::with_limits(state, ServiceLimits::default())
    }

    #[must_use]
    pub fn with_limits(mut state: ServiceState, limits: ServiceLimits) -> Self {
        let generation = state.generation;

        let query_engine = state.generation.map(|generation| {
            Arc::new(QueryEngine::build(
                generation,
                std::mem::take(&mut state.documents),
            ))
        });
        Self {
            folder_roots: RefCell::new(state.folder_roots.clone()),
            state,
            limits,
            generation: RefCell::new(generation),
            query_engine: RefCell::new(query_engine),
            pending_scans: RefCell::new(VecDeque::new()),
            pending_paths: RefCell::new(BTreeMap::new()),
            pending_checks: RefCell::new(BTreeMap::new()),
            indexing: Cell::new(IndexingStatus::Running),
            registrations: RefCell::default(),
            watched: RefCell::default(),
            folder_root_config: None,
            shutdown_policy: RefCell::new(ShutdownPolicy::Deny),
            shutdown_requested: Cell::new(false),
            history: RefCell::new(None),
        }
    }

    pub fn with_folder_root_config_file(
        state: ServiceState,
        limits: ServiceLimits,
        config_path: impl Into<PathBuf>,
    ) -> Result<Self, IpcError> {
        Self::with_profile_cache(state, limits, config_path.into(), false)
    }

    pub fn with_profile_cache(
        state: ServiceState,
        limits: ServiceLimits,
        config_path: PathBuf,
        allow_default: bool,
    ) -> Result<Self, IpcError> {
        let store = read_folder_root_config_file(&config_path)?;
        let folder_roots = folder_root_statuses_from_config_store(&store);
        let mut service = Self::with_limits(state, limits);
        if allow_default {
            *service.history.get_mut() =
                Some(history::Activity::load(&config_path, history::now()));
        }
        service.indexing.set(controls::load_pause(&config_path));
        service.folder_roots = RefCell::new(folder_roots);
        let cache = ffinder_index_store::folder_cache::FolderCache::beside(&config_path)
            .with_profile_default(allow_default);
        let recovered = cache.recover();
        service.folder_root_config = Some(RefCell::new(ServiceFolderRootConfig {
            cache_error: recovered.is_err(),
            cache_owner: None,
            persisted: Default::default(),
            cache: matches!(recovered, Ok(true)).then_some(cache),
            path: config_path,
            pending_changes: BTreeMap::new(),
            store,
        }));
        service.prune_history();
        Ok(service)
    }

    pub fn bind_cache_owner(&mut self, owner: &Arc<fs::File>) {
        if let Some(config) = &mut self.folder_root_config {
            let config = config.get_mut();
            config.cache_owner = Some(Arc::downgrade(owner));
            if let Some(cache) = &mut config.cache {
                cache.bind_owner(owner);
            }
        }
    }

    fn handle_cache(&self, action: CacheAction) -> IpcResponse {
        let failed = || IpcResponse::Error {
            code: IpcErrorCode::PermissionDenied,
            message: "Cannot manage the index cache. Check the directory and its permissions."
                .into(),
        };
        let Some(config) = &self.folder_root_config else {
            return failed();
        };
        let mut config = config.borrow_mut();
        let Some(owner) = config
            .cache_owner
            .as_ref()
            .and_then(std::sync::Weak::upgrade)
        else {
            return failed();
        };
        let mut cache = config.cache.clone().unwrap_or_else(|| {
            ffinder_index_store::folder_cache::FolderCache::beside(&config.path)
        });
        let directory = std::path::absolute(cache.directory())
            .unwrap_or_else(|_| cache.directory().to_owned())
            .to_string_lossy()
            .into_owned();
        if action == CacheAction::Status {
            if config.cache_error {
                return failed();
            }
            return IpcResponse::CacheStatus {
                directory,
                enabled: config.cache.is_some(),
            };
        }
        let result = match action {
            CacheAction::Enable => cache.enable(),
            CacheAction::Clear | CacheAction::Disable => {
                cache.clear(action == CacheAction::Disable)
            }
            CacheAction::Status => unreachable!(),
        };
        let enabled = match result.and_then(|_| cache.enabled()) {
            Ok(enabled) => enabled,
            Err(_) => {
                config.cache_error = true;
                config.cache = None;
                config.persisted.clear();
                return failed();
            }
        };
        cache.bind_owner(&owner);
        config.cache_error = false;
        config.cache = enabled.then_some(cache);
        config.persisted.clear();
        if action == CacheAction::Enable {
            for root in config.store.roots() {
                if ffinder_core_model::is_absolute_filesystem_path(root.root_path()) {
                    self.queue_folder_scan(root.id().as_str().to_owned());
                }
            }
        }
        IpcResponse::CacheStatus { enabled, directory }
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
            IpcRequest::Indexing(_) | IpcRequest::FolderExclusions { .. }
                if !self.owns_index(client_sid) =>
            {
                IpcResponse::Error {
                    code: IpcErrorCode::PermissionDenied,
                    message: "Only the service owner can manage indexing.".into(),
                }
            }
            IpcRequest::Indexing(action) => self.handle_indexing(action, indexing::unix_seconds()),
            IpcRequest::FolderExclusions { id, exclusions } => {
                let editing = exclusions.is_some();
                let reply = self.handle_exclusions(id, exclusions);
                if editing && reply.error_code().is_none() {
                    self.prune_history();
                }
                reply
            }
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
            IpcRequest::Search(request) => self
                .prepare_search(request)
                .map(|job| job.run(&CancellationToken::new()))
                .unwrap_or_else(|error| error),
            IpcRequest::Cancel(_) => cancellation_not_found(),
            IpcRequest::Rebuild(request) => self.handle_rebuild(request),
            IpcRequest::FolderRoots => IpcResponse::FolderRoots {
                roots: self.reported_roots(|_| false),
            },
            IpcRequest::FolderSetup { paths, exclusions } => self.setup_folders(paths, exclusions),
            IpcRequest::FolderRootAdd { id, path } => self.handle_folder_root_add(id, path),
            IpcRequest::FolderRootRemove { id } => {
                let reply = self.run_update(&id, indexing::IndexAction::Remove);
                if reply.error_code().is_none() {
                    self.prune_history();
                }
                reply
            }
            IpcRequest::FolderRootRebuild { id, force } => {
                self.handle_folder_root_rebuild(id, force)
            }
            IpcRequest::FolderRootWatchEvent { id, kind, path } => {
                self.handle_folder_root_watch_event(id, kind, path)
            }
            IpcRequest::FolderRootReconcile { id, force } => {
                self.handle_folder_root_reconcile(id, force)
            }
            IpcRequest::Cache(action) => self.handle_cache(action),
            IpcRequest::ChangeHistory(action) => self.handle_history(client_sid, action),
            IpcRequest::Shutdown => {
                if self
                    .shutdown_policy
                    .borrow()
                    .authorizes(client_sid, client_is_admin)
                {
                    self.shutdown_requested.set(true);
                    IpcResponse::ShutdownAccepted
                } else {
                    IpcResponse::Error {
                        code: IpcErrorCode::PermissionDenied,
                        message: "shutdown requires authorization".to_owned(),
                    }
                }
            }
        }
    }

    fn prepare_search(&self, request: SearchRequest) -> Result<SearchJob, IpcResponse> {
        if request.query.len() > self.limits.max_query_bytes {
            return Err(IpcResponse::Error {
                code: IpcErrorCode::RequestTooLarge,
                message: "query exceeds maximum request size".into(),
            });
        }
        if request.page.limit == 0 || request.page.limit > self.limits.max_page_limit {
            return Err(IpcResponse::Error {
                code: IpcErrorCode::PageLimitExceeded,
                message: "page limit must be positive and within the service limit".into(),
            });
        }
        if request.preferred.len() > MAX_PREFERRED_PATHS {
            return Err(IpcResponse::Error {
                code: IpcErrorCode::RequestTooLarge,
                message: "too many preferred paths".into(),
            });
        }
        let engine = self
            .query_engine
            .borrow()
            .clone()
            .ok_or_else(|| IpcResponse::Error {
                code: IpcErrorCode::InvalidQuery,
                message: "search is unavailable until an index generation is ready".into(),
            })?;
        let query = (!request.query.trim().is_empty())
            .then(|| parse_query(&request.query))
            .transpose()
            .map_err(|diagnostic| IpcResponse::Error {
                code: IpcErrorCode::InvalidQuery,
                message: format!("invalid query: {:?}", diagnostic.kind()),
            })?;
        Ok(SearchJob {
            engine,
            query,
            page: request.page,
            sort: request.sort,
            preferred: request.preferred,
            scanning: false,
            preview: None,
        })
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

    fn setup_folders(&self, paths: Vec<String>, exclusions: Vec<String>) -> IpcResponse {
        let invalid = |message: &str| IpcResponse::Error {
            code: IpcErrorCode::InvalidQuery,
            message: message.to_owned(),
        };
        let Some(config) = &self.folder_root_config else {
            return invalid("Setup requires a service with saved folder settings.");
        };
        if paths.is_empty() || paths.len() > 64 || exclusions.len() > 128 {
            return invalid("Choose 1 to 64 locations and up to 128 exclusions.");
        }
        let rules = match controls::parse_exclusions(&exclusions) {
            Ok(rules) => rules,
            Err(message) => return invalid(message),
        };
        let mut config = config.borrow_mut();
        let mut candidate = config.store.clone();
        let mut added = Vec::new();
        let mut number = 1;
        for path in paths {
            let location = Path::new(&path);
            if !ffinder_core_model::is_absolute_filesystem_path(location)
                || location
                    .components()
                    .any(|c| matches!(c, std::path::Component::ParentDir))
                || path.contains(['*', '?', '\n', '\r'])
            {
                return invalid("Use absolute paths without wildcards or .. components.");
            }
            let mut existing = candidate.roots().iter();
            if existing.any(|root| locations_overlap(&root.root_path().to_string_lossy(), &path)) {
                return invalid(LOCATIONS_OVERLAP);
            }
            let id = loop {
                let id =
                    FolderRootId::new(format!("location-{number}")).expect("generated identifier");
                number += 1;
                if !candidate.roots().iter().any(|root| root.id() == &id) {
                    break id;
                }
            };
            let root = FolderRootConfig::new(id.clone(), location.to_owned())
                .with_exclude_rules(rules.clone());
            if candidate.add(root).is_err() {
                return invalid("Unable to add this location.");
            }
            added.push(FolderRootStatus::stale(
                id.as_str(),
                path,
                "configured; scan required",
            ));
        }
        if let Err(response) = config.commit(
            candidate,
            added
                .iter()
                .map(|root| (root.id.clone(), Some(PathBuf::from(&root.path)))),
        ) {
            return response;
        }
        let mut roots = self.folder_roots.borrow_mut();
        roots.extend(added);
        IpcResponse::FolderRoots {
            roots: roots.clone(),
        }
    }

    fn handle_folder_root_add(&self, id: String, path: String) -> IpcResponse {
        if !ffinder_core_model::is_absolute_filesystem_path(Path::new(&path)) {
            return IpcResponse::Error {
                code: IpcErrorCode::InvalidQuery,
                message: "Choose an absolute filesystem path, such as C:\\Projects.".into(),
            };
        }
        let known = self.folder_roots.borrow();
        if known.iter().all(|root| root.id != id)
            && known
                .iter()
                .any(|root| locations_overlap(&root.path, &path))
        {
            return IpcResponse::Error {
                code: IpcErrorCode::InvalidQuery,
                message: LOCATIONS_OVERLAP.into(),
            };
        }
        drop(known);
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
        let mut candidate = config.store.clone();
        match candidate.add(root) {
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

        if let Err(response) = config.commit(candidate, [(id.clone(), Some(PathBuf::from(&path)))])
        {
            return response;
        }

        let root = FolderRootStatus::stale(id, path, "configured; scan required");
        self.folder_roots.borrow_mut().push(root.clone());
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
        let mut candidate = config.store.clone();
        if !candidate.remove(&root_id) {
            return IpcResponse::Error {
                code: IpcErrorCode::NotFound,
                message: "folder root id was not found".to_owned(),
            };
        }
        if config.cache_error
            || config
                .cache
                .as_ref()
                .is_some_and(|cache| cache.discard(&id).is_err())
        {
            return IpcResponse::Error {
                code: IpcErrorCode::PermissionDenied,
                message: "Could not clear the folder snapshot. Check cache permissions and retry."
                    .into(),
            };
        }
        config.persisted.remove(&id);
        if let Err(response) = config.commit(candidate, [(id.clone(), None)]) {
            return response;
        }
        self.folder_roots.borrow_mut().retain(|root| root.id != id);
        IpcResponse::FolderRootRemoved { id }
    }

    fn handle_folder_root_rebuild(&self, id: String, force: bool) -> IpcResponse {
        if !force {
            return IpcResponse::Error {
                code: IpcErrorCode::PermissionDenied,
                message: "folder root rebuild requires explicit force confirmation".to_owned(),
            };
        }
        self.run_update(&id, indexing::IndexAction::Rebuild)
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
        match kind {
            FolderRootWatchEventKind::Offline => {
                // A registration from before must not count afterwards.
                self.poll_registrations();
                self.watched.borrow_mut().remove(&id);
            }
            FolderRootWatchEventKind::Online => {
                self.watched.borrow_mut().insert(id.clone());
            }
            _ => {}
        }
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
        self.run_update(&id, indexing::IndexAction::Reconcile)
    }

    /// Drain committed edits for the autonomous host, keeping the final path
    /// per ID even if a remove and re-add happened between ticks.
    pub fn take_folder_root_changes(&self) -> BTreeMap<String, Option<PathBuf>> {
        self.folder_root_config
            .as_ref()
            .map(|config| std::mem::take(&mut config.borrow_mut().pending_changes))
            .unwrap_or_default()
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
                .filter(|root| ffinder_core_model::is_absolute_filesystem_path(root.root_path()))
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
}

/// Status details are notes separated by " | ".
fn add_detail(root: &mut FolderRootStatus, note: &str) {
    let detail = root.detail.get_or_insert_default();
    if !detail.is_empty() {
        detail.push_str(" | ");
    }
    detail.push_str(note);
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
    write_atomic(path, store.to_text().as_bytes(), ".ffinder-config-stage-")
}

fn write_atomic(path: &Path, bytes: &[u8], prefix: &str) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let mut staged = tempfile::Builder::new()
        .prefix(prefix)
        .tempfile_in(parent)?;
    staged.write_all(bytes)?;
    staged.as_file().sync_all()?;
    staged.persist(path).map_err(|error| error.error)?;
    Ok(())
}

fn folder_root_statuses_from_config_store(store: &FolderRootConfigStore) -> Vec<FolderRootStatus> {
    store
        .roots()
        .iter()
        .map(|root| {
            if !ffinder_core_model::is_absolute_filesystem_path(root.root_path()) {
                return FolderRootStatus::offline(
                    root.id().as_str(),
                    root.root_path().to_string_lossy(),
                    "Invalid saved path. Remove this folder and add its absolute path.",
                );
            }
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

fn encode_payload(output: &mut Vec<u8>, payload: &IpcPayload, version: u8) {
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
            if version >= 5 {
                output.push(encode_sort(request.sort));
            }
            if version >= 8 {
                write_string_vec(output, &request.preferred);
            }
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
        IpcPayload::Request(IpcRequest::FolderSetup { paths, exclusions }) => {
            output.push(14);
            write_string_vec(output, paths);
            write_string_vec(output, exclusions);
        }
        IpcPayload::Request(IpcRequest::FolderRoots) => output.push(6),
        IpcPayload::Request(IpcRequest::Indexing(action)) => {
            output.extend_from_slice(&[15, *action as u8]);
        }
        IpcPayload::Request(IpcRequest::FolderExclusions { id, exclusions }) => {
            output.push(16);
            write_string(output, id);
            output.push(u8::from(exclusions.is_some()));
            if let Some(entries) = exclusions {
                write_string_vec(output, entries);
            }
        }
        IpcPayload::Response(IpcResponse::Indexing(status)) => {
            output.push(115);
            match status {
                IndexingStatus::Running => output.push(0),
                IndexingStatus::Manual => output.push(1),
                IndexingStatus::Until(end) => {
                    output.push(2);
                    write_u64(output, *end);
                }
            }
        }
        IpcPayload::Response(IpcResponse::FolderExclusions { id, exclusions }) => {
            output.push(116);
            write_string(output, id);
            write_string_vec(output, exclusions);
        }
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
        IpcPayload::Request(IpcRequest::ChangeHistory(action)) => {
            output.push(19);
            action.encode(output);
        }
        IpcPayload::Request(IpcRequest::Shutdown) => output.push(12),
        IpcPayload::Request(IpcRequest::Cache(action)) => {
            output.push(13);
            output.push(match action {
                CacheAction::Status => 0,
                CacheAction::Enable => 1,
                CacheAction::Disable => 2,
                CacheAction::Clear => 3,
            });
        }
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
        IpcPayload::Response(
            result @ (IpcResponse::Search {
                generation, rows, ..
            }
            | IpcResponse::FilePage {
                generation, rows, ..
            }),
        ) => {
            if let IpcResponse::FilePage {
                total,
                scanning,
                preview,
                ..
            } = result
            {
                output.push(114);
                write_u64(output, *total as u64);
                output.push(u8::from(*scanning));
                output.push(u8::from(*preview));
            } else {
                output.push(103);
            }
            write_u64(output, generation.get());
            write_u64(output, rows.len() as u64);
            for row in rows {
                write_u64(output, row.item_id().get());
                write_string(output, row.path());
                write_search_result_source(output, row.source());
                if version >= 3 {
                    if let Some(metadata) = row.metadata() {
                        output.push(match metadata.kind {
                            ItemKind::File => 1,
                            ItemKind::Directory => 2,
                            ItemKind::Other => 3,
                        });
                        write_u64(output, metadata.size_bytes);
                        write_u64(output, u64::from(metadata.modified_yyyymmdd));
                        if version >= 6 {
                            write_u64(output, u64::from(metadata.times.modified));
                            write_u64(output, u64::from(metadata.times.created));
                        }
                    } else {
                        output.push(0);
                    }
                }
            }
            if let IpcResponse::Search {
                next_offset,
                corrected,
                ..
            } = result
            {
                match next_offset {
                    Some(offset) => {
                        output.push(1);
                        write_u64(output, *offset as u64);
                    }
                    None => output.push(0),
                }
                if version >= 8 {
                    write_optional_string(output, corrected.as_deref());
                }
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
        IpcPayload::Response(IpcResponse::ChangeHistory(page)) => {
            output.push(119);
            page.encode(output);
        }
        IpcPayload::Response(IpcResponse::ShutdownAccepted) => output.push(112),
        IpcPayload::Response(IpcResponse::CacheStatus { enabled, directory }) => {
            output.push(113);
            write_string(output, directory);
            output.push(u8::from(*enabled));
        }
    }
}

fn decode_payload(cursor: &mut ByteCursor<'_>, version: u8) -> Result<IpcPayload, IpcError> {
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
            sort: if version >= 5 {
                decode_sort(cursor.read_u8()?)?
            } else {
                None
            },
            preferred: if version >= 8 {
                cursor.read_string_vec()?
            } else {
                Vec::new()
            },
        }))),
        4 => Ok(IpcPayload::Request(IpcRequest::Cancel(CancelRequest {
            cancellation_id: cursor.read_string()?,
        }))),
        5 => Ok(IpcPayload::Request(IpcRequest::Rebuild(RebuildRequest {
            target: cursor.read_string()?,
            force: decode_bool(cursor.read_u8()?)?,
        }))),
        6 => Ok(IpcPayload::Request(IpcRequest::FolderRoots)),
        15 if version >= 9 => Ok(IpcPayload::Request(IpcRequest::Indexing(
            match cursor.read_u8()? {
                0 => IndexingAction::Status,
                1 => IndexingAction::Pause15,
                2 => IndexingAction::Pause60,
                3 => IndexingAction::PauseUntilResumed,
                4 => IndexingAction::Resume,
                _ => return Err(malformed("invalid indexing duration")),
            },
        ))),
        16 if version >= 9 => Ok(IpcPayload::Request(IpcRequest::FolderExclusions {
            id: cursor.read_string()?,
            exclusions: decode_bool(cursor.read_u8()?)?
                .then(|| cursor.read_string_vec())
                .transpose()?,
        })),
        115 if version >= 9 => Ok(IpcPayload::Response(IpcResponse::Indexing(
            match cursor.read_u8()? {
                0 => IndexingStatus::Running,
                1 => IndexingStatus::Manual,
                2 => IndexingStatus::Until(cursor.read_u64()?),
                _ => return Err(malformed("invalid indexing status")),
            },
        ))),
        116 if version >= 9 => Ok(IpcPayload::Response(IpcResponse::FolderExclusions {
            id: cursor.read_string()?,
            exclusions: cursor.read_string_vec()?,
        })),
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
        14 if version >= 4 => Ok(IpcPayload::Request(IpcRequest::FolderSetup {
            paths: cursor.read_string_vec()?,
            exclusions: cursor.read_string_vec()?,
        })),
        13 if version >= 4 => Ok(IpcPayload::Request(IpcRequest::Cache(
            match cursor.read_u8()? {
                0 => CacheAction::Status,
                1 => CacheAction::Enable,
                2 => CacheAction::Disable,
                3 => CacheAction::Clear,
                _ => return Err(malformed("invalid cache operation")),
            },
        ))),
        19 if version >= 9 => Ok(IpcPayload::Request(IpcRequest::ChangeHistory(
            HistoryAction::decode(cursor)?,
        ))),
        119 if version >= 9 => Ok(IpcPayload::Response(IpcResponse::ChangeHistory(
            HistoryPage::decode(cursor)?,
        ))),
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
        tag @ (103 | 114) if tag == 103 || version >= 4 => {
            let browse = if tag == 114 {
                Some((
                    cursor.read_usize()?,
                    decode_bool(cursor.read_u8()?)?,
                    decode_bool(cursor.read_u8()?)?,
                ))
            } else {
                None
            };
            let generation = SnapshotGeneration::new(cursor.read_u64()?);
            let row_count = cursor.read_count(17)?;
            let mut rows = Vec::with_capacity(row_count);
            for _ in 0..row_count {
                let item_id = ItemId::new(cursor.read_u64()?);
                let path = cursor.read_string()?;
                let source = cursor.read_search_result_source()?;
                let mut row = SearchResultRow::new_with_source(item_id, path, source);
                if version >= 3 {
                    let kind = match cursor.read_u8()? {
                        0 => None,
                        1 => Some(ItemKind::File),
                        2 => Some(ItemKind::Directory),
                        3 => Some(ItemKind::Other),
                        _ => return Err(malformed("invalid result kind")),
                    };
                    if let Some(kind) = kind {
                        let size = cursor.read_u64()?;
                        let mut date = || {
                            u32::try_from(cursor.read_u64()?)
                                .map_err(|_| malformed("invalid result date"))
                        };
                        row = row.with_metadata(kind, size, date()?);
                        if version >= 6 {
                            row = row.with_times(FileTimes {
                                modified: date()?,
                                created: date()?,
                            });
                        }
                    }
                }
                rows.push(row);
            }
            if let Some((total, scanning, preview)) = browse {
                if total > u32::MAX as usize
                    || total < rows.len()
                    || preview && (!scanning || rows.len() > FILE_PAGE_SIZE)
                {
                    return Err(malformed("invalid file page"));
                }
                return Ok(IpcPayload::Response(IpcResponse::FilePage {
                    generation,
                    rows,
                    total,
                    scanning,
                    preview,
                }));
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
                corrected: if version >= 8 {
                    cursor.read_optional_string()?
                } else {
                    None
                },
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
        113 if version >= 4 => Ok(IpcPayload::Response(IpcResponse::CacheStatus {
            directory: cursor.read_string()?,
            enabled: match cursor.read_u8()? {
                0 => false,
                1 => true,
                _ => return Err(malformed("invalid cache status")),
            },
        })),
        _ => Err(malformed("unknown IPC payload tag")),
    }
}

const SORT_FIELDS: [SortField; 8] = [
    SortField::Name,
    SortField::Path,
    SortField::Size,
    SortField::Modified,
    SortField::Kind,
    SortField::Source,
    SortField::Created,
    SortField::Relevance,
];

/// Zero means no order. Each field then takes an ascending and a descending
/// value.
fn encode_sort(sort: Option<SortOrder>) -> u8 {
    sort.map_or(0, |sort| {
        let field = match sort.field {
            SortField::Name => 0,
            SortField::Path => 1,
            SortField::Size => 2,
            SortField::Modified => 3,
            SortField::Kind => 4,
            SortField::Source => 5,
            SortField::Created => 6,
            SortField::Relevance => 7,
        };
        1 + field * 2 + u8::from(sort.descending)
    })
}

fn decode_sort(value: u8) -> Result<Option<SortOrder>, IpcError> {
    let Some(value) = value.checked_sub(1) else {
        return Ok(None);
    };
    let field = SORT_FIELDS
        .get(usize::from(value / 2))
        .ok_or_else(|| malformed("invalid sort tag"))?;
    Ok(Some(SortOrder {
        field: *field,
        descending: value % 2 == 1,
    }))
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

    // Validate collection counts against the remaining frame before allocation.
    fn read_count(&mut self, minimum_bytes: usize) -> Result<usize, IpcError> {
        let count = self.read_usize()?;
        if count > self.bytes.len().saturating_sub(self.offset) / minimum_bytes {
            return Err(malformed("collection length exceeds IPC message"));
        }
        Ok(count)
    }

    fn read_string_vec(&mut self) -> Result<Vec<String>, IpcError> {
        let count = self.read_count(8)?;
        let mut values = Vec::with_capacity(count);
        for _ in 0..count {
            values.push(self.read_string()?);
        }
        Ok(values)
    }

    fn read_volume_status_vec(&mut self) -> Result<Vec<VolumeStatus>, IpcError> {
        let count = self.read_count(10)?;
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
        let count = self.read_count(18)?;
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
        _ => Err(malformed("unknown IPC error code")),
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

/// Process-lifetime ownership of a service endpoint, independent of how
/// many short-lived connections are currently open.
pub struct PipeReservation {
    #[cfg(windows)]
    _event: OwnedEventHandle,
}

impl NamedPipeName {
    pub fn reserve_host(&self) -> Result<PipeReservation, PipeTransportError> {
        #[cfg(not(windows))]
        return Err(PipeTransportError::new(
            PipeTransportErrorCode::UnsupportedPlatform,
            "Windows host required",
        ));
        #[cfg(windows)]
        {
            const ERROR_ALREADY_EXISTS: u32 = 183;
            let name: Vec<u16> = format!(
                r"Global\FFinder-Host-{}",
                self.segment().to_ascii_lowercase()
            )
            .encode_utf16()
            .chain([0])
            .collect();
            let mut security = WindowsSecurityDescriptor::from_sddl(
                PipeSecurityDescriptor::default_local_service()?.sddl(),
            )?;
            // SAFETY: attributes and terminated name outlive the call.
            // Read the creating thread's last error before another API call.
            let (raw, error) = unsafe {
                let raw = pipe_sys::CreateEventW(security.attributes_mut(), 1, 0, name.as_ptr());
                (raw, pipe_sys::GetLastError())
            };
            if raw.is_null() {
                return Err(PipeTransportError {
                    code: PipeTransportErrorCode::Win32,
                    message: "cannot reserve service endpoint".into(),
                    win32_code: Some(error),
                });
            }
            let event = OwnedEventHandle { raw };
            if error == ERROR_ALREADY_EXISTS {
                return Err(PipeTransportError::new(
                    PipeTransportErrorCode::Win32,
                    "another host already owns this service endpoint",
                ));
            }
            Ok(PipeReservation { _event: event })
        }
    }

    pub fn for_current_user() -> Result<Self, PipeTransportError> {
        Self::new(format!("ffinder-user-{}", current_process_user_sid()?))
    }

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
    pub fn default_local_service() -> Result<Self, PipeTransportError> {
        let sid = current_process_user_sid()?;
        Ok(Self {
            sddl: format!("O:{sid}D:P(A;;GA;;;{sid})"),
        })
    }

    #[must_use]
    pub fn sddl(&self) -> &str {
        &self.sddl
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PipeTransportErrorCode {
    InvalidPipeName,
    InvalidSecurityDescriptor,
    FrameTooLarge,
    TruncatedFrame,
    FrameTimeout,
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ServerIdentity {
    pub pid: u32,
    pub start_time: u64,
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
        send_request_platform(pipe_name, identity, request).map(|(resp, _)| resp)
    }

    pub fn send_request_with_server_identity(
        pipe_name: &NamedPipeName,
        identity: ClientIdentity,
        request: IpcRequest,
    ) -> Result<(IpcResponse, Option<ServerIdentity>), PipeTransportError> {
        send_request_platform(pipe_name, identity, request)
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
        serve_until_stopped_platform(
            pipe_name,
            service,
            stop,
            Some(ServeTick {
                interval: tick_interval,
                tick,
                wake: None,
            }),
        )
    }

    /// Like [`Self::serve_until_stopped_with_tick`], and also runs `tick`
    /// shortly after `wake` is signaled.
    pub fn serve_until_stopped_with_wake(
        pipe_name: &NamedPipeName,
        service: &ServiceCore,
        stop: &StopSignal,
        tick_interval: Duration,
        wake: &WakeSignal,
        tick: &mut dyn FnMut(&ServiceCore),
    ) -> Result<usize, PipeTransportError> {
        serve_until_stopped_platform(
            pipe_name,
            service,
            stop,
            Some(ServeTick {
                interval: tick_interval,
                tick,
                wake: Some(wake),
            }),
        )
    }
}

/// Periodic tick for interruptible serving. A wake signal runs it early.
struct ServeTick<'a> {
    interval: Duration,
    tick: &'a mut dyn FnMut(&ServiceCore),
    wake: Option<&'a WakeSignal>,
}

/// Groups a burst of wake signals. Later signals do not extend the wait.
#[cfg(windows)]
const WAKE_DELAY: Duration = Duration::from_millis(200);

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
        self.event.signal();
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

/// Cloneable signal that asks the serve loop to run its tick early.
#[cfg(windows)]
#[derive(Clone)]
pub struct WakeSignal {
    event: Arc<OwnedEventHandle>,
}

#[cfg(windows)]
impl WakeSignal {
    pub fn new() -> Result<Self, PipeTransportError> {
        Ok(Self {
            event: Arc::new(OwnedEventHandle::new_auto_reset()?),
        })
    }

    pub fn signal(&self) {
        self.event.signal();
    }
}

#[cfg(not(windows))]
#[derive(Clone)]
pub struct WakeSignal;

#[cfg(not(windows))]
impl WakeSignal {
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
        Self::new(true)
    }

    fn new_auto_reset() -> Result<Self, PipeTransportError> {
        Self::new(false)
    }

    fn new(manual_reset: bool) -> Result<Self, PipeTransportError> {
        // SAFETY: CreateEventW with null attributes and name creates an
        // unnamed, initially non-signaled (FALSE) event; failure is reported
        // as a null handle.
        let raw = unsafe { pipe_sys::CreateEventW(null_mut(), i32::from(manual_reset), 0, null()) };
        if raw.is_null() {
            return Err(PipeTransportError::win32("CreateEventW"));
        }
        Ok(Self { raw })
    }

    fn signal(&self) {
        // SAFETY: `self.raw` is a live event handle owned by this wrapper;
        // SetEvent is documented and safe to call from any thread.
        unsafe {
            let _ = pipe_sys::SetEvent(self.raw);
        }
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
) -> Result<(IpcResponse, Option<ServerIdentity>), PipeTransportError> {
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

#[cfg(windows)]
fn serve_one_platform(
    pipe_name: &NamedPipeName,
    service: &ServiceCore,
) -> Result<(), PipeTransportError> {
    let pipe = PipeHandle::create_server(pipe_name)?;
    pipe.connect()?;
    serve_connected_request(pipe, service, None)
}

/// Serves exactly one request/response exchange on an already-connected pipe
/// instance: read the framed request, capture the client identity through
/// impersonation, dispatch it to the service core, write the framed response,
/// and close the instance. Shared by the blocking `serve_one` path and the
/// overlapped `serve_until_stopped` loop.
#[cfg(windows)]
fn serve_connected_request(
    pipe: PipeHandle,
    service: &ServiceCore,
    work: Option<&mut work::Work>,
) -> Result<(), PipeTransportError> {
    let request_bytes = pipe.read_frame(PipeHandle::FRAME_TIMEOUT)?;
    let client = pipe.capture_client_identity()?;
    require_current_user(&client.sid)?;
    let envelope = IpcEnvelope::decode(&request_bytes).map_err(|error| {
        PipeTransportError::new(
            PipeTransportErrorCode::IpcDecodeFailed,
            format!("IPC request decode failed: {:?}", error.code()),
        )
    })?;
    let reply = work::Reply {
        version: envelope.version(),
        search_offset: match envelope.payload() {
            IpcPayload::Request(IpcRequest::Search(request)) => request.page.offset,
            _ => 0,
        },
        pipe,
        id: envelope.request_id(),
    };
    let response = match envelope.payload() {
        IpcPayload::Request(IpcRequest::FolderRootWatchEvent { .. }) => IpcResponse::Error {
            code: IpcErrorCode::PermissionDenied,
            message: "watcher events are internal".to_owned(),
        },
        IpcPayload::Request(request) => {
            if let Some(work) = work {
                return work.dispatch(service, client, request.clone(), reply);
            }
            service.handle_request_for_client(&client.sid, client.is_admin, request.clone())
        }
        IpcPayload::Response(_) => IpcResponse::Error {
            code: IpcErrorCode::MalformedMessage,
            message: "server expected request envelope".to_owned(),
        },
    };
    reply.send(response)
}

/// Declared after the operation storage and event. Drop runs before
/// either is released, including when a tick or a completion panics.
#[cfg(windows)]
struct PendingAccept<'a> {
    pipe: &'a PipeHandle,
    operation: &'a mut pipe_sys::Overlapped,
    armed: bool,
}

#[cfg(windows)]
impl Drop for PendingAccept<'_> {
    fn drop(&mut self) {
        if self.armed {
            cancel_pending_overlapped(self.pipe, self.operation);
        }
    }
}
/// Serve loop with an interruptible accept.
///
/// Each iteration creates a fresh overlapped pipe instance and starts an
/// asynchronous `ConnectNamedPipe`, then waits on
/// `WaitForMultipleObjects(stop_event, connect_event, search_done)`: the stop
/// signal cancels the pending accept and returns, a completed connect serves
/// exactly one request through [`serve_connected_request`], and a finished
/// search sends its reply while the accept stays pending. After a served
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
    let (tick_interval, mut tick, wake) = match tick {
        Some(tick) => (Some(tick.interval), Some(tick.tick), tick.wake),
        None => (None, None, None),
    };
    let mut work = work::Work::new(service)?;
    let mut last_tick = Instant::now();
    let mut wake_at: Option<Instant> = None;
    let mut run_tick_if_due =
        |last_tick: &mut Instant, wake_at: &mut Option<Instant>, service: &ServiceCore| -> bool {
            if let (Some(interval), Some(tick)) = (tick_interval, tick.as_mut())
                && (last_tick.elapsed() >= interval
                    || wake_at.is_some_and(|at| Instant::now() >= at))
            {
                *wake_at = None;
                tick(service);
                *last_tick = Instant::now();
                return service.shutdown_requested();
            }
            false
        };
    loop {
        // Run periodic work first so a busy accept loop cannot starve ticks.
        if run_tick_if_due(&mut last_tick, &mut wake_at, service) {
            return Ok(served);
        }
        work.poll(service);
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
        let pipe = PipeHandle::create_server_overlapped(pipe_name, stop)?;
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
            let mut pending = PendingAccept {
                pipe: &pipe,
                operation: &mut overlapped,
                armed: true,
            };
            let handles = [
                stop.raw_handle(),
                connect_event.raw,
                work.search_done.raw,
                wake.map_or(null_mut(), |wake| wake.event.raw),
            ];
            // The last handle is only valid when a wake signal was supplied.
            let handle_count = if wake.is_some() { 4 } else { 3 };
            loop {
                let timeout_ms = match tick_interval {
                    Some(interval) => {
                        let mut remaining = interval.saturating_sub(last_tick.elapsed());
                        if let Some(at) = wake_at {
                            remaining = remaining.min(at.saturating_duration_since(Instant::now()));
                        }
                        (remaining.as_millis() as u32).max(1)
                    }
                    None => pipe_sys::INFINITE,
                };
                let timeout_ms = if work.running() {
                    timeout_ms.min(work::COMPLETION_POLL_MS)
                } else {
                    timeout_ms
                };
                // SAFETY: every counted event outlives this wait.
                let wait = unsafe {
                    pipe_sys::WaitForMultipleObjects(handle_count, handles.as_ptr(), 0, timeout_ms)
                };
                if wait == pipe_sys::WAIT_OBJECT_0 {
                    // Stop signaled: cancel the pending connect and wait for
                    // the cancellation to complete so the kernel no longer
                    // references the stack-allocated OVERLAPPED before it
                    // drops.

                    return Ok(served);
                } else if wait == pipe_sys::WAIT_OBJECT_0 + 1 {
                    let mut transferred = 0_u32;
                    let completed = unsafe {
                        pipe_sys::GetOverlappedResult(
                            pipe.raw,
                            (pending.operation as *mut pipe_sys::Overlapped).cast::<c_void>(),
                            &mut transferred,
                            0,
                        )
                    } != 0;
                    if !completed {
                        return Err(PipeTransportError::win32("GetOverlappedResult"));
                    }
                    pending.armed = false;
                    break;
                } else if wait == pipe_sys::WAIT_TIMEOUT
                    || (pipe_sys::WAIT_OBJECT_0 + 2..=pipe_sys::WAIT_OBJECT_0 + 3).contains(&wait)
                {
                    if wait == pipe_sys::WAIT_OBJECT_0 + 3 {
                        wake_at.get_or_insert_with(|| Instant::now() + WAKE_DELAY);
                    }
                    // Finished search, wake or periodic tick while the
                    // accept stays pending.
                    if run_tick_if_due(&mut last_tick, &mut wake_at, service) {
                        return Ok(served);
                    }
                    work.poll(service);
                } else {
                    // Capture the wait failure before cancellation clobbers
                    // the thread's last error.
                    let error = unsafe { pipe_sys::GetLastError() };

                    return Err(PipeTransportError {
                        code: PipeTransportErrorCode::Win32,
                        message: "WaitForMultipleObjects".to_owned(),
                        win32_code: Some(error),
                    });
                }
            }
        }
        match serve_connected_request(pipe, service, Some(&mut work)) {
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

/// Cancels an in-flight overlapped operation on `pipe` and drains its
/// completion so the kernel releases the caller's OVERLAPPED structure.
///
/// The calling thread submitted the operation. Even if cancellation races
/// completion, both the stack buffer and OVERLAPPED must remain live until
/// the kernel has finished with them.
#[cfg(windows)]
fn cancel_pending_overlapped(pipe: &PipeHandle, overlapped: &mut pipe_sys::Overlapped) {
    // SAFETY: the pipe, operation and manual reset event are still owned by
    // the caller. A blocking drain also covers an unsuccessful CancelIo.
    unsafe {
        pipe_sys::CancelIo(pipe.raw);
        let mut transferred = 0;
        pipe_sys::GetOverlappedResult(
            pipe.raw,
            (overlapped as *mut pipe_sys::Overlapped).cast::<c_void>(),
            &mut transferred,
            1,
        );
    }
}

#[cfg(windows)]
fn send_request_platform(
    pipe_name: &NamedPipeName,
    identity: ClientIdentity,
    request: IpcRequest,
) -> Result<(IpcResponse, Option<ServerIdentity>), PipeTransportError> {
    let pipe = PipeHandle::connect_client(pipe_name)?;
    let server_identity = query_server_identity(&pipe);
    let response_budget = match &request {
        IpcRequest::FolderRootReconcile { .. }
        | IpcRequest::FolderRootRebuild { .. }
        | IpcRequest::FolderRootRemove { .. } => Duration::from_secs(300),
        IpcRequest::Search(_) => Duration::from_secs(60),
        _ => Duration::from_secs(3),
    };
    pipe.write_frame(
        &IpcEnvelope::request(DEFAULT_TRANSPORT_REQUEST_ID, identity, request).encode(),
    )?;
    let response_bytes = pipe.read_frame(response_budget)?;
    let response_envelope = IpcEnvelope::decode(&response_bytes).map_err(|error| {
        PipeTransportError::new(
            PipeTransportErrorCode::IpcDecodeFailed,
            format!("IPC response decode failed: {:?}", error.code()),
        )
    })?;
    if response_envelope.request_id() != DEFAULT_TRANSPORT_REQUEST_ID {
        return Err(PipeTransportError::new(
            PipeTransportErrorCode::IpcDecodeFailed,
            "IPC reply has the wrong request ID",
        ));
    }
    match response_envelope.payload() {
        IpcPayload::Response(response) => Ok((response.clone(), server_identity)),
        IpcPayload::Request(_) => Err(PipeTransportError::new(
            PipeTransportErrorCode::IpcDecodeFailed,
            "client expected response envelope",
        )),
    }
}

#[cfg(windows)]
fn query_server_identity(pipe: &PipeHandle) -> Option<ServerIdentity> {
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    let mut pid = 0u32;
    // SAFETY: pipe.raw is a valid connected named pipe handle owned by `pipe`.
    if unsafe { pipe_sys::GetNamedPipeServerProcessId(pipe.raw, &mut pid) } == 0 || pid == 0 {
        return None;
    }
    // SAFETY: pid came from GetNamedPipeServerProcessId; handle is closed below.
    let process = unsafe { pipe_sys::OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return None;
    }
    let mut created = pipe_sys::FileTime::default();
    let mut exited = pipe_sys::FileTime::default();
    let mut kernel = pipe_sys::FileTime::default();
    let mut user = pipe_sys::FileTime::default();
    // SAFETY: process is valid and all four FILETIME outputs are distinct and writable.
    let ok = unsafe {
        pipe_sys::GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user)
    };
    // SAFETY: process handle is owned by this function.
    unsafe { pipe_sys::CloseHandle(process) };
    if ok == 0 {
        return None;
    }
    let start_time = (u64::from(created.high) << 32) | u64::from(created.low);
    (start_time != 0).then_some(ServerIdentity { pid, start_time })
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
    /// `PipeHandle` (guaranteed by `serve_until_stopped_platform`, which
    /// holds `&StopSignal` across the whole loop).
    stop: Option<pipe_sys::Handle>,
}

#[cfg(windows)]
fn require_current_user(peer_sid: &str) -> Result<(), PipeTransportError> {
    if current_process_user_sid()? != peer_sid {
        return Err(PipeTransportError::new(
            PipeTransportErrorCode::IdentityCaptureFailed,
            "pipe peer belongs to another account",
        ));
    }
    Ok(())
}

#[cfg(all(test, windows))]
#[test]
fn rejects_other_account_before_using_pipe() {
    assert_eq!(
        require_current_user("S-1-0-0").unwrap_err().code(),
        PipeTransportErrorCode::IdentityCaptureFailed
    );
    assert!(require_current_user(&current_process_user_sid().unwrap()).is_ok());
}

#[cfg(windows)]
impl PipeHandle {
    fn create_server(pipe_name: &NamedPipeName) -> Result<Self, PipeTransportError> {
        Self::create_server_with_open_mode(pipe_name, pipe_sys::PIPE_ACCESS_DUPLEX, false, None)
    }

    fn create_server_overlapped(
        pipe_name: &NamedPipeName,
        stop: &StopSignal,
    ) -> Result<Self, PipeTransportError> {
        Self::create_server_with_open_mode(
            pipe_name,
            pipe_sys::PIPE_ACCESS_DUPLEX | pipe_sys::FILE_FLAG_OVERLAPPED,
            true,
            Some(stop.raw_handle()),
        )
    }

    fn create_server_with_open_mode(
        pipe_name: &NamedPipeName,
        open_mode: u32,
        overlapped: bool,
        stop: Option<pipe_sys::Handle>,
    ) -> Result<Self, PipeTransportError> {
        let wide_name = pipe_name.to_wide_null();
        let mut security = WindowsSecurityDescriptor::from_sddl(
            PipeSecurityDescriptor::default_local_service()?.sddl(),
        )?;
        let raw = unsafe {
            pipe_sys::CreateNamedPipeW(
                wide_name.as_ptr(),
                open_mode,
                pipe_sys::PIPE_TYPE_BYTE
                    | pipe_sys::PIPE_READMODE_BYTE
                    | pipe_sys::PIPE_WAIT
                    | pipe_sys::PIPE_REJECT_REMOTE_CLIENTS,
                if overlapped {
                    work::MAX_PENDING_CLIENTS as u32 + 1
                } else {
                    1
                },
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

    fn owner_sid(&self) -> Result<String, PipeTransportError> {
        let mut owner = null_mut();
        let mut descriptor = null_mut();
        // SAFETY: self owns a live pipe. Both output pointers are writable.
        // Only owner information is requested, so unused outputs are null.
        let status = unsafe {
            pipe_sys::GetSecurityInfo(
                self.raw,
                pipe_sys::SE_KERNEL_OBJECT,
                pipe_sys::OWNER_SECURITY_INFORMATION,
                &mut owner,
                null_mut(),
                null_mut(),
                null_mut(),
                &mut descriptor,
            )
        };
        if status != 0 || descriptor.is_null() {
            return Err(PipeTransportError::new(
                PipeTransportErrorCode::IdentityCaptureFailed,
                format!("pipe owner lookup failed with Win32 error {status}"),
            ));
        }
        let result = if owner.is_null() {
            Err(PipeTransportError::new(
                PipeTransportErrorCode::IdentityCaptureFailed,
                "pipe owner missing",
            ))
        } else {
            sid_to_string(owner)
        };
        // SAFETY: the owner SID was borrowed from this descriptor. Its string
        // is now owned and the successful GetSecurityInfo allocation is freed once.
        unsafe {
            pipe_sys::LocalFree(descriptor);
        }
        result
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
                    pipe_sys::SECURITY_SQOS_PRESENT
                        | pipe_sys::SECURITY_SQOS_IDENTIFICATION
                        | pipe_sys::FILE_FLAG_OVERLAPPED,
                    null_mut(),
                )
            };
            if raw != pipe_sys::INVALID_HANDLE_VALUE {
                let pipe = Self {
                    raw,
                    overlapped: true,
                    stop: None,
                };
                require_current_user(&pipe.owner_sid()?)?;
                return Ok(pipe);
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

    fn write_frame(&self, payload: &[u8]) -> Result<(), PipeTransportError> {
        let frame = PipeFrame::encode(payload)?;
        self.write_all(&frame)
    }

    fn read_frame(&self, budget: Duration) -> Result<Vec<u8>, PipeTransportError> {
        let mut raw_len = [0_u8; 4];
        let deadline = Instant::now() + budget;
        self.read_exact(&mut raw_len, deadline)?;
        let payload_len = u32::from_le_bytes(raw_len) as usize;
        if payload_len > PipeFrame::MAX_PAYLOAD_BYTES {
            return Err(PipeTransportError::new(
                PipeTransportErrorCode::FrameTooLarge,
                "pipe frame payload exceeds maximum size",
            ));
        }
        let mut payload = vec![0_u8; payload_len];
        self.read_exact(&mut payload, deadline)?;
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

    fn read_exact(
        &self,
        mut bytes: &mut [u8],
        deadline: Instant,
    ) -> Result<(), PipeTransportError> {
        if self.overlapped {
            return self.overlapped_read(bytes, deadline);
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

    // Bound a complete local frame, including partial reads. Search and
    // rebuild execution have separate lifetimes outside this budget.
    const FRAME_TIMEOUT: Duration = Duration::from_millis(350);

    /// Write path for FILE_FLAG_OVERLAPPED handles: every WriteFile call
    /// passes a per-call OVERLAPPED with its own manual-reset event and the
    /// result is collected through GetOverlappedResult with bWait = TRUE.
    fn overlapped_write(&self, mut bytes: &[u8]) -> Result<(), PipeTransportError> {
        let deadline = Instant::now() + Self::FRAME_TIMEOUT;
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
            let written = self.complete_overlapped(ok, &mut overlapped, "WriteFile", deadline)?;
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
    fn overlapped_read(
        &self,
        mut bytes: &mut [u8],
        deadline: Instant,
    ) -> Result<(), PipeTransportError> {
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
            let read = self.complete_overlapped(ok, &mut overlapped, "ReadFile", deadline)?;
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
        deadline: Instant,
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
            {
                let handles = [self.stop.unwrap_or(null_mut()), overlapped.h_event];
                let waits = if self.stop.is_some() {
                    &handles[..]
                } else {
                    &handles[1..]
                };
                let remaining = deadline
                    .saturating_duration_since(Instant::now())
                    .as_millis() as u32;
                // SAFETY: the completion event and optional host stop event
                // remain live through this wait and any cancellation drain.
                let wait = unsafe {
                    pipe_sys::WaitForMultipleObjects(
                        waits.len() as u32,
                        waits.as_ptr(),
                        0,
                        remaining,
                    )
                };
                if self.stop.is_some() && wait == pipe_sys::WAIT_OBJECT_0 {
                    cancel_pending_overlapped(self, overlapped);
                    return Err(PipeTransportError::new(
                        PipeTransportErrorCode::Stopped,
                        format!("stop signal interrupted {operation}"),
                    ));
                } else if wait == pipe_sys::WAIT_TIMEOUT {
                    cancel_pending_overlapped(self, overlapped);
                    return Err(PipeTransportError::new(
                        PipeTransportErrorCode::FrameTimeout,
                        "pipe frame deadline exceeded",
                    ));
                } else if wait != pipe_sys::WAIT_OBJECT_0 + (waits.len() as u32 - 1) {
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
        // SAFETY: the guard exists only after successful impersonation,
        // stays on the serving thread, and reverts on every return path.
        // Windows requires termination if the original identity cannot
        // be restored. Never dispatch another request under a client token.
        if unsafe { pipe_sys::RevertToSelf() } == 0 {
            std::process::abort();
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
    pub const PIPE_REJECT_REMOTE_CLIENTS: u32 = 8;
    pub const SE_KERNEL_OBJECT: i32 = 6;
    pub const OWNER_SECURITY_INFORMATION: u32 = 1;
    pub const PIPE_WAIT: u32 = 0x0000_0000;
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

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct FileTime {
        pub low: u32,
        pub high: u32,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub fn GetCurrentThread() -> Handle;
        pub fn GetCurrentProcess() -> Handle;
        pub fn GetNamedPipeServerProcessId(pipe: Handle, server_process_id: *mut u32) -> i32;
        pub fn OpenProcess(desired_access: u32, inherit_handle: i32, process_id: u32) -> Handle;
        pub fn GetProcessTimes(
            process: Handle,
            creation_time: *mut FileTime,
            exit_time: *mut FileTime,
            kernel_time: *mut FileTime,
            user_time: *mut FileTime,
        ) -> i32;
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
        pub fn GetSecurityInfo(
            handle: Handle,
            object_type: i32,
            info: u32,
            owner: *mut *mut c_void,
            group: *mut *mut c_void,
            dacl: *mut *mut c_void,
            sacl: *mut *mut c_void,
            descriptor: *mut *mut c_void,
        ) -> u32;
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

#[cfg(all(test, windows))]
#[test]
fn silent_server_cannot_hold_a_client_read_open_forever() {
    let pipe =
        NamedPipeName::new(format!("ffinder-timeout-client-{}", std::process::id())).unwrap();
    let server = PipeHandle::create_server(&pipe).unwrap();
    let client = PipeHandle::connect_client(&pipe).unwrap();
    server.connect().unwrap();
    let error = client.read_frame(Duration::from_millis(40)).unwrap_err();
    assert_eq!(error.code(), PipeTransportErrorCode::FrameTimeout);
}
