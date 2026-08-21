//! GUI state and eframe application boundary for FFinder.

use std::{fs, io::Write, path::Path, process::Command};

use atomicwrites::{AllowOverwrite, AtomicFile};
use eframe::egui;
use egui_extras::{Column, TableBuilder};
use ffinder_core_model::SnapshotGeneration;
use ffinder_ipc::{
    CURRENT_PROTOCOL_VERSION, CancelRequest, ClientIdentity, FolderRootFreshness, FolderRootStatus,
    IpcErrorCode, IpcRequest, IpcResponse, NamedPipeName, NamedPipeTransport, PageSpec,
    PipeTransportError, PipeTransportErrorCode, SearchRequest, ServiceHealth, StatusResponse,
    VolumeFreshness, VolumeStatus,
};
use ffinder_query_engine::SearchResultSource;
use ffinder_user_profile::{
    Bookmark, GuiPanelPreference, GuiPreferences, GuiResultColumn, GuiResultColumnPreference,
    GuiSortColumnPreference, GuiSortPreference, SavedFilter, SortDirectionPreference, UserProfile,
    UserProfileSettings, WindowGeometry, default_profile_path,
};

pub const DEFAULT_GUI_PIPE_SEGMENT: &str = "ffinder-service";
pub const DEFAULT_PAGE_LIMIT: usize = 50;
pub const SYSTEM_WIDE_METADATA_WARNING: &str = "FFinder MVP uses local system-wide metadata mode. Results may include file names and paths from indexed local volumes for clients allowed to query the service. This mode is not ACL-aware and is intended for trusted single-user or developer machines.";

pub trait GuiIpcClient {
    fn send(&mut self, request: IpcRequest) -> Result<IpcResponse, GuiServiceError>;
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum GuiServiceError {
    ServiceUnavailable { message: String },
    Transport { message: String },
    TimedOut { cancellation_id: String },
}

impl GuiServiceError {
    #[must_use]
    pub fn service_unavailable(message: impl Into<String>) -> Self {
        Self::ServiceUnavailable {
            message: message.into(),
        }
    }

    #[must_use]
    pub fn transport(message: impl Into<String>) -> Self {
        Self::Transport {
            message: message.into(),
        }
    }

    #[must_use]
    pub fn timed_out(cancellation_id: impl Into<String>) -> Self {
        Self::TimedOut {
            cancellation_id: cancellation_id.into(),
        }
    }
}

pub struct RealGuiIpcClient {
    pipe_name: NamedPipeName,
}

impl RealGuiIpcClient {
    #[must_use]
    pub fn with_pipe_name(pipe_name: NamedPipeName) -> Self {
        Self { pipe_name }
    }

    pub fn default_local_service() -> Result<Self, GuiServiceError> {
        let pipe_name = NamedPipeName::new(DEFAULT_GUI_PIPE_SEGMENT).map_err(|error| {
            GuiServiceError::transport(format!("invalid default service pipe name: {error:?}"))
        })?;
        Ok(Self { pipe_name })
    }
}

impl GuiIpcClient for RealGuiIpcClient {
    fn send(&mut self, request: IpcRequest) -> Result<IpcResponse, GuiServiceError> {
        NamedPipeTransport::send_request(
            &self.pipe_name,
            ClientIdentity::local_user("GUI"),
            request,
        )
        .map_err(map_transport_error)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuiStatus {
    pub health: ServiceHealth,
    pub generation: Option<SnapshotGeneration>,
    pub client_sid: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuiSearchResult {
    pub name: String,
    pub path: String,
    pub size_text: String,
    pub modified_text: String,
    pub kind_text: String,
    pub source_text: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuiSavedFilter {
    pub name: String,
    pub query: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuiBookmark {
    pub name: String,
    pub path: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum GuiServiceIssue {
    ServiceUnavailable { message: String },
    RebuildRequired { message: String },
    StaleIndex { message: String },
    UnsupportedVersion { message: String },
    UnexpectedResponse { message: String },
    PermissionDenied { message: String },
    Transport { message: String },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum GuiSearchIssue {
    InvalidQuery { message: String },
    PermissionDenied { message: String },
    ServiceUnavailable { message: String },
    Cancelled,
    UnexpectedResponse { message: String },
    Transport { message: String },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuiProfileIssue {
    pub message: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GuiSortColumn {
    Name,
    Path,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SortDirection {
    Ascending,
    Descending,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GuiPanel {
    Search,
    Settings,
    Diagnostics,
}

/// HUD view of the service connection, driving the status banner, action
/// enablement, and the auto-retry schedule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionState {
    /// Status has never been fetched in this session.
    Connecting,
    /// The service answers but is still bringing the index up.
    Starting,
    Connected,
    Disconnected,
    /// Connected, but the service reports an index rebuild is required.
    Rebuilding,
    /// The service accepted a shutdown and is stopping.
    ShuttingDown,
    /// The service refused this client.
    PermissionDenied,
}

impl ConnectionState {
    /// The safe next action for this state, or `None` when nothing is wrong.
    #[must_use]
    pub const fn next_action(self) -> Option<&'static str> {
        match self {
            Self::Connected => None,
            Self::Connecting => {
                Some("Wait for the first status reply, or use Refresh to retry now")
            }
            Self::Starting => {
                Some("Wait for the service to finish starting; results may be incomplete")
            }
            Self::Disconnected => Some("Start the FFinder service, then use Refresh to reconnect"),
            Self::Rebuilding => Some("Wait for the rebuild to finish; results may be incomplete"),
            Self::ShuttingDown => Some("Wait for the service to stop, then start it again"),
            Self::PermissionDenied => {
                Some("Sign in as an account allowed to use FFinder, then use Refresh")
            }
        }
    }
}

/// Why a single folder root is degraded while the connection itself is fine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuiRootAdvisoryKind {
    /// Indexed, but the service has not reconciled recent changes.
    Stale,
    /// The root's storage is not currently reachable.
    Offline,
}

impl GuiRootAdvisoryKind {
    /// The safe next action for this root.
    #[must_use]
    pub const fn next_action(self) -> &'static str {
        match self {
            Self::Stale => "Rebuild this root to pick up missed changes",
            Self::Offline => "Reconnect the drive or share, or remove this root",
        }
    }
}

/// A keyboard-invocable action on the selected result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuiResultAction {
    Open,
    OpenContainingFolder,
    CopyPath,
}

impl GuiResultAction {
    const fn verb(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::OpenContainingFolder => "open the containing folder for",
            Self::CopyPath => "copy the path for",
        }
    }
}

/// The shell boundary result actions run through. Keeping it behind a trait
/// lets the selection and error-feedback logic be tested without launching a
/// real Explorer window or touching the clipboard.
pub trait GuiShell {
    /// Errors carry the reason so the GUI can show actionable feedback.
    fn open_file(&mut self, path: &str) -> Result<(), String>;
    fn open_containing_folder(&mut self, path: &str) -> Result<(), String>;
    fn copy_text(&mut self, text: &str) -> Result<(), String>;
}

/// A per-root advisory: one degraded root, not a degraded connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuiRootAdvisory {
    pub id: String,
    pub path: String,
    pub kind: GuiRootAdvisoryKind,
    pub message: String,
    pub next_action: &'static str,
}

const RETRY_BACKOFF_INITIAL: std::time::Duration = std::time::Duration::from_secs(1);
const RETRY_BACKOFF_CAP: std::time::Duration = std::time::Duration::from_secs(30);

pub struct FFinderGuiState {
    search_text: String,
    status: Option<GuiStatus>,
    volumes: Vec<VolumeStatus>,
    folder_roots: Vec<FolderRootStatus>,
    service_issue: Option<GuiServiceIssue>,
    search_issue: Option<GuiSearchIssue>,
    search_results: Vec<GuiSearchResult>,
    next_offset: Option<usize>,
    is_searching: bool,
    active_cancellation_id: Option<String>,
    next_search_number: u64,
    metadata_warning_accepted: bool,
    panel: GuiPanel,
    sort: Option<(GuiSortColumn, SortDirection)>,
    last_action_issue: Option<String>,
    folder_root_issue: Option<String>,
    profile_path: String,
    profile_issue: Option<GuiProfileIssue>,
    saved_filters: Vec<GuiSavedFilter>,
    bookmarks: Vec<GuiBookmark>,
    window_geometry: Option<WindowGeometry>,
    result_columns: Vec<GuiResultColumnPreference>,
    connection_state: ConnectionState,
    retry_backoff: std::time::Duration,
    selected_result: Option<usize>,
    search_focus_requested: bool,
}

impl Default for FFinderGuiState {
    fn default() -> Self {
        Self::new()
    }
}

impl FFinderGuiState {
    #[must_use]
    pub fn new() -> Self {
        Self {
            search_text: String::new(),
            status: None,
            volumes: Vec::new(),
            folder_roots: Vec::new(),
            service_issue: None,
            search_issue: None,
            search_results: Vec::new(),
            next_offset: None,
            is_searching: false,
            active_cancellation_id: None,
            next_search_number: 1,
            metadata_warning_accepted: false,
            panel: GuiPanel::Search,
            sort: None,
            last_action_issue: None,
            folder_root_issue: None,
            profile_path: String::new(),
            profile_issue: None,
            saved_filters: Vec::new(),
            bookmarks: Vec::new(),
            window_geometry: None,
            result_columns: GuiPreferences::default().result_columns().to_vec(),
            connection_state: ConnectionState::Connecting,
            retry_backoff: RETRY_BACKOFF_INITIAL,
            selected_result: None,
            search_focus_requested: true,
        }
    }

    /// The highlighted result row, if any. Selection starts empty so the
    /// first arrow keypress lands on the first row.
    #[must_use]
    pub const fn selected_result(&self) -> Option<usize> {
        self.selected_result
    }

    /// Moves the highlight down one row, clamping at the last result rather
    /// than wrapping.
    pub fn select_next_result(&mut self) {
        if self.search_results.is_empty() {
            self.selected_result = None;
            return;
        }
        let last = self.search_results.len() - 1;
        self.selected_result = Some(match self.selected_result {
            None => 0,
            Some(current) => current.saturating_add(1).min(last),
        });
    }

    /// Moves the highlight up one row, clamping at the first result.
    pub fn select_previous_result(&mut self) {
        if self.search_results.is_empty() {
            self.selected_result = None;
            return;
        }
        self.selected_result = Some(match self.selected_result {
            None => 0,
            Some(current) => current.saturating_sub(1),
        });
    }

    /// Highlights a specific row, ignoring out-of-range indices.
    pub fn select_result(&mut self, index: usize) {
        if index < self.search_results.len() {
            self.selected_result = Some(index);
        }
    }

    /// Path of the highlighted result.
    #[must_use]
    pub fn selected_result_path(&self) -> Option<&str> {
        self.selected_result
            .and_then(|index| self.search_results.get(index))
            .map(|result| result.path.as_str())
    }

    #[must_use]
    pub fn last_action_issue(&self) -> Option<&str> {
        self.last_action_issue.as_deref()
    }

    /// Runs `action` against the highlighted result. Does nothing when there
    /// is no selection; a shell failure becomes actionable feedback.
    pub fn activate_selected_result<S: GuiShell + ?Sized>(
        &mut self,
        shell: &mut S,
        action: GuiResultAction,
    ) {
        let Some(path) = self.selected_result_path().map(ToOwned::to_owned) else {
            return;
        };
        let outcome = match action {
            GuiResultAction::Open => shell.open_file(&path),
            GuiResultAction::OpenContainingFolder => shell.open_containing_folder(&path),
            GuiResultAction::CopyPath => shell.copy_text(&path),
        };
        self.last_action_issue = outcome
            .err()
            .map(|error| format!("could not {} {path}: {error}", action.verb()));
    }

    /// The HUD became visible again: put the caret back in the search box so
    /// typing works immediately after a reopen.
    pub const fn on_hud_shown(&mut self) {
        self.search_focus_requested = true;
    }

    /// The HUD was hidden. Results and selection are deliberately retained so
    /// reopening resumes where the user left off.
    pub const fn on_hud_hidden(&mut self) {}

    /// Consumes a pending focus request; returns true at most once per request
    /// so the search box is not re-focused on every frame.
    pub const fn take_search_focus_request(&mut self) -> bool {
        let requested = self.search_focus_requested;
        self.search_focus_requested = false;
        requested
    }

    /// Keeps the highlight valid after the result list changes.
    fn clamp_selection(&mut self) {
        match self.search_results.len() {
            0 => self.selected_result = None,
            len => {
                if let Some(current) = self.selected_result {
                    self.selected_result = Some(current.min(len - 1));
                }
            }
        }
    }

    #[must_use]
    pub const fn connection_state(&self) -> ConnectionState {
        self.connection_state
    }

    /// Whether the elapsed time since the last connection attempt satisfies
    /// the current retry backoff.
    #[must_use]
    pub fn retry_due(&self, elapsed_since_last_attempt: std::time::Duration) -> bool {
        elapsed_since_last_attempt >= self.retry_backoff
    }

    /// Whether service-backed actions (search, rebuild, folder mutations)
    /// should be enabled. The service answers while starting and rebuilding,
    /// so those stay usable; the remaining states cannot succeed.
    #[must_use]
    pub const fn actions_enabled(&self) -> bool {
        matches!(
            self.connection_state,
            ConnectionState::Connected | ConnectionState::Rebuilding | ConnectionState::Starting
        )
    }

    /// Banner text describing a non-nominal connection state.
    #[must_use]
    pub fn connection_banner(&self) -> Option<String> {
        match self.connection_state {
            ConnectionState::Connected => None,
            ConnectionState::Connecting => Some("Connecting to the FFinder service...".to_owned()),
            ConnectionState::Starting => {
                Some("Service is starting; results may be incomplete".to_owned())
            }
            ConnectionState::Disconnected => Some(
                "Service unavailable - retrying automatically; results may be stale".to_owned(),
            ),
            ConnectionState::Rebuilding => {
                Some("Service is rebuilding the index; results may be incomplete".to_owned())
            }
            ConnectionState::ShuttingDown => Some("Service is shutting down".to_owned()),
            ConnectionState::PermissionDenied => Some("Service refused this client".to_owned()),
        }
    }

    /// The safe next action for the current connection state.
    #[must_use]
    pub const fn connection_next_action(&self) -> Option<&'static str> {
        self.connection_state.next_action()
    }

    /// Per-root advisories for roots the service reports as degraded. These
    /// are independent of [`Self::connection_state`]: a healthy connection can
    /// still carry an offline root.
    #[must_use]
    pub fn root_advisories(&self) -> Vec<GuiRootAdvisory> {
        self.folder_roots
            .iter()
            .filter_map(|root| {
                let kind = match root.freshness {
                    FolderRootFreshness::Fresh => return None,
                    FolderRootFreshness::Stale => GuiRootAdvisoryKind::Stale,
                    FolderRootFreshness::Offline => GuiRootAdvisoryKind::Offline,
                };
                let message = root.detail.clone().unwrap_or_else(|| match kind {
                    GuiRootAdvisoryKind::Stale => {
                        format!("{} has unreconciled changes", root.path)
                    }
                    GuiRootAdvisoryKind::Offline => format!("{} is not reachable", root.path),
                });
                Some(GuiRootAdvisory {
                    id: root.id.clone(),
                    path: root.path.clone(),
                    kind,
                    message,
                    next_action: kind.next_action(),
                })
            })
            .collect()
    }

    /// Marks the connection as shutting down (set when a shutdown request
    /// is accepted, until the next successful status refresh).
    pub fn mark_shutting_down(&mut self) {
        self.connection_state = ConnectionState::ShuttingDown;
    }

    fn record_connection_failure(&mut self) {
        // The first failure waits the initial backoff; consecutive failures
        // double it up to the cap.
        self.retry_backoff = if self.connection_state == ConnectionState::Disconnected {
            (self.retry_backoff * 2).min(RETRY_BACKOFF_CAP)
        } else {
            RETRY_BACKOFF_INITIAL
        };
        self.connection_state = ConnectionState::Disconnected;
    }

    fn record_connection_success(&mut self, health: ServiceHealth) {
        self.retry_backoff = RETRY_BACKOFF_INITIAL;
        self.connection_state = match health {
            ServiceHealth::RebuildRequired => ConnectionState::Rebuilding,
            ServiceHealth::Starting => ConnectionState::Starting,
            ServiceHealth::Ready => ConnectionState::Connected,
        };
    }

    /// A reachable service that refuses this client. Auto-retry still runs
    /// (permission can be regained), so consecutive denials must back off the
    /// same way transport failures do rather than polling every second.
    fn record_permission_denied(&mut self) {
        self.retry_backoff = if self.connection_state == ConnectionState::PermissionDenied {
            (self.retry_backoff * 2).min(RETRY_BACKOFF_CAP)
        } else {
            RETRY_BACKOFF_INITIAL
        };
        self.connection_state = ConnectionState::PermissionDenied;
    }

    pub fn refresh_status<C: GuiIpcClient + ?Sized>(&mut self, client: &mut C) {
        self.service_issue = None;
        if let Err(issue) = negotiate(client).map_err(service_issue_from_error_response) {
            self.service_issue = Some(issue);
            self.status = None;
            self.record_connection_failure();
            return;
        }

        match client.send(IpcRequest::Status) {
            Ok(IpcResponse::Status(status)) => {
                self.record_connection_success(status.health);
                self.apply_status(status);
            }
            Ok(IpcResponse::Error { code, message }) => {
                self.service_issue = Some(service_issue_from_ipc_error(code, message));
                if code == IpcErrorCode::PermissionDenied {
                    self.status = None;
                    self.record_permission_denied();
                } else if code == IpcErrorCode::Overloaded {
                    self.status = None;
                    self.record_connection_failure();
                }
            }
            Ok(_) => {
                self.service_issue = Some(GuiServiceIssue::UnexpectedResponse {
                    message: "service returned an unexpected status response".to_owned(),
                });
            }
            Err(error) => {
                self.service_issue = Some(service_issue_from_service_error(error));
                self.status = None;
                self.record_connection_failure();
            }
        }
    }

    /// Refreshes service status, then retrieves folder roots only while the
    /// just-refreshed connection state permits service-backed actions.
    pub fn refresh_status_and_folder_roots<C: GuiIpcClient + ?Sized>(&mut self, client: &mut C) {
        self.refresh_status(client);
        if self.actions_enabled() {
            self.refresh_folder_roots(client);
        }
    }

    pub fn refresh_folder_roots<C: GuiIpcClient + ?Sized>(&mut self, client: &mut C) {
        self.service_issue = None;
        if let Err(error) = negotiate(client) {
            let connection_failed = matches!(&error, IpcResponseOrServiceError::Service(_));
            self.service_issue = Some(service_issue_from_error_response(error));
            self.folder_roots.clear();
            if connection_failed {
                self.record_connection_failure();
            }
            return;
        }

        match client.send(IpcRequest::FolderRoots) {
            Ok(IpcResponse::FolderRoots { roots }) => {
                self.folder_roots = roots;
                self.folder_root_issue = None;
            }
            Ok(IpcResponse::Error { code, message }) => {
                self.service_issue = Some(service_issue_from_ipc_error(code, message));
            }
            Ok(_) => {
                self.service_issue = Some(GuiServiceIssue::UnexpectedResponse {
                    message: "service returned an unexpected folder root response".to_owned(),
                });
            }
            Err(error) => {
                self.service_issue = Some(service_issue_from_service_error(error));
                self.folder_roots.clear();
                self.record_connection_failure();
            }
        }
    }

    /// Adds a configured folder root through the service. The GUI never
    /// writes the service configuration directly.
    pub fn add_folder_root<C: GuiIpcClient + ?Sized>(
        &mut self,
        client: &mut C,
        id: impl Into<String>,
        path: impl Into<String>,
    ) {
        let id = id.into();
        let path = path.into();
        self.run_folder_root_action(client, "add", IpcRequest::FolderRootAdd { id, path });
    }

    /// Removes a configured folder root through the service.
    pub fn remove_folder_root<C: GuiIpcClient + ?Sized>(
        &mut self,
        client: &mut C,
        id: impl Into<String>,
    ) {
        self.run_folder_root_action(
            client,
            "remove",
            IpcRequest::FolderRootRemove { id: id.into() },
        );
    }

    /// Requests an explicit forced rescan of one configured folder root.
    pub fn rebuild_folder_root<C: GuiIpcClient + ?Sized>(
        &mut self,
        client: &mut C,
        id: impl Into<String>,
    ) {
        self.run_folder_root_action(
            client,
            "rebuild",
            IpcRequest::FolderRootRebuild {
                id: id.into(),
                force: true,
            },
        );
    }

    fn run_folder_root_action<C: GuiIpcClient + ?Sized>(
        &mut self,
        client: &mut C,
        action: &str,
        request: IpcRequest,
    ) {
        self.folder_root_issue = None;
        if !self.actions_enabled() {
            self.folder_root_issue =
                Some("service is not connected; reconnect before managing folder roots".to_owned());
            return;
        }
        if let Err(error) = negotiate(client) {
            let connection_failed = matches!(&error, IpcResponseOrServiceError::Service(_));
            self.folder_root_issue = Some(folder_root_action_error(action, error));
            if connection_failed {
                self.record_connection_failure();
            }
            return;
        }

        let (request_kind, requested_id) = match &request {
            IpcRequest::FolderRootAdd { id, .. } => (FolderRootActionKind::Add, id.clone()),
            IpcRequest::FolderRootRemove { id } => (FolderRootActionKind::Remove, id.clone()),
            IpcRequest::FolderRootRebuild { id, .. } => (FolderRootActionKind::Rebuild, id.clone()),
            _ => unreachable!("folder root action must use a folder root request"),
        };

        match (request_kind, client.send(request)) {
            (FolderRootActionKind::Add, Ok(IpcResponse::FolderRootChanged { root }))
                if root.id == requested_id =>
            {
                self.upsert_folder_root(root)
            }
            (FolderRootActionKind::Remove, Ok(IpcResponse::FolderRootRemoved { id }))
                if id == requested_id =>
            {
                self.folder_roots.retain(|root| root.id != id);
            }
            (FolderRootActionKind::Rebuild, Ok(IpcResponse::FolderRootRebuilt { root, .. }))
                if root.id == requested_id =>
            {
                self.upsert_folder_root(root)
            }
            (FolderRootActionKind::Add, Ok(IpcResponse::FolderRootChanged { .. }))
            | (FolderRootActionKind::Remove, Ok(IpcResponse::FolderRootRemoved { .. }))
            | (FolderRootActionKind::Rebuild, Ok(IpcResponse::FolderRootRebuilt { .. })) => {
                self.folder_root_issue = Some(format!(
                    "could not {action} folder root: service responded for a different root; refresh the root list and retry"
                ));
            }
            (_, Ok(IpcResponse::Error { code, message })) => {
                self.folder_root_issue = Some(folder_root_ipc_error(action, code, message));
            }
            (_, Ok(_)) => {
                self.folder_root_issue = Some(format!(
                    "could not {action} folder root: service returned an unexpected response; refresh the root list and retry"
                ));
            }
            (_, Err(error)) => {
                self.folder_root_issue = Some(folder_root_service_error(action, error));
                self.record_connection_failure();
            }
        }
    }

    fn upsert_folder_root(&mut self, root: FolderRootStatus) {
        if let Some(existing) = self
            .folder_roots
            .iter_mut()
            .find(|existing| existing.id == root.id)
        {
            *existing = root;
        } else {
            self.folder_roots.push(root);
        }
    }

    fn apply_status(&mut self, response: StatusResponse) {
        self.status = Some(GuiStatus {
            health: response.health,
            generation: response.generation,
            client_sid: response.client_sid,
        });
        self.volumes = response.volume_statuses;
        self.service_issue = match response.health {
            ServiceHealth::RebuildRequired => Some(GuiServiceIssue::RebuildRequired {
                message: "index rebuild required".to_owned(),
            }),
            ServiceHealth::Starting | ServiceHealth::Ready
                if self.volumes.iter().any(|volume| {
                    matches!(
                        volume.freshness,
                        VolumeFreshness::Dirty
                            | VolumeFreshness::Replaying
                            | VolumeFreshness::RebuildRequired
                    )
                }) =>
            {
                Some(GuiServiceIssue::StaleIndex {
                    message: "index is stale or replaying".to_owned(),
                })
            }
            ServiceHealth::Starting | ServiceHealth::Ready => None,
        };
    }

    pub fn run_search<C: GuiIpcClient + ?Sized>(&mut self, client: &mut C) {
        if self.search_text.trim().is_empty() {
            self.search_issue = Some(GuiSearchIssue::InvalidQuery {
                message: "enter a search query".to_owned(),
            });
            self.search_results.clear();
            self.selected_result = None;
            return;
        }

        if self.active_cancellation_id.is_some() {
            self.cancel_search(client);
        }

        if let Err(issue) = negotiate(client).map_err(search_issue_from_error_response) {
            self.search_issue = Some(issue);
            self.search_results.clear();
            self.selected_result = None;
            return;
        }

        let cancellation_id = self.next_cancellation_id();
        self.is_searching = true;
        self.active_cancellation_id = Some(cancellation_id.clone());
        self.search_issue = None;

        let request = IpcRequest::Search(SearchRequest {
            query: self.search_text.clone(),
            page: PageSpec {
                offset: 0,
                limit: DEFAULT_PAGE_LIMIT,
            },
            cancellation_id: Some(cancellation_id),
        });
        self.apply_search_response(client.send(request));
    }

    pub fn load_next_page<C: GuiIpcClient + ?Sized>(&mut self, client: &mut C) {
        let Some(offset) = self.next_offset else {
            return;
        };
        if self.search_text.trim().is_empty() {
            return;
        }
        if let Err(issue) = negotiate(client).map_err(search_issue_from_error_response) {
            self.search_issue = Some(issue);
            return;
        }

        let cancellation_id = self.next_cancellation_id();
        self.is_searching = true;
        self.active_cancellation_id = Some(cancellation_id.clone());
        let request = IpcRequest::Search(SearchRequest {
            query: self.search_text.clone(),
            page: PageSpec {
                offset,
                limit: DEFAULT_PAGE_LIMIT,
            },
            cancellation_id: Some(cancellation_id),
        });
        let previous_len = self.search_results.len();
        match client.send(request) {
            Ok(IpcResponse::Search {
                rows, next_offset, ..
            }) => {
                self.search_results
                    .extend(rows.iter().map(row_to_gui_result));
                self.apply_sort();
                self.next_offset = next_offset;
                self.search_issue = None;
                // Appending a page must not move the user's highlight.
                self.clamp_selection();
            }
            response => {
                self.search_results.truncate(previous_len);
                self.apply_search_response(response);
            }
        }
        self.is_searching = false;
        self.active_cancellation_id = None;
    }

    fn apply_search_response(&mut self, response: Result<IpcResponse, GuiServiceError>) {
        match response {
            Ok(IpcResponse::Search {
                rows, next_offset, ..
            }) => {
                self.search_results = rows.iter().map(row_to_gui_result).collect();
                self.apply_sort();
                self.next_offset = next_offset;
                self.search_issue = None;
                // A fresh result set invalidates the old highlight.
                self.selected_result = None;
            }
            Ok(IpcResponse::Cancelled) => {
                self.search_issue = Some(GuiSearchIssue::Cancelled);
            }
            Ok(IpcResponse::Error { code, message }) => {
                self.search_issue = Some(search_issue_from_ipc_error(code, message));
                self.search_results.clear();
                self.selected_result = None;
                self.next_offset = None;
            }
            Ok(_) => {
                self.search_issue = Some(GuiSearchIssue::UnexpectedResponse {
                    message: "service returned an unexpected search response".to_owned(),
                });
                self.search_results.clear();
                self.selected_result = None;
                self.next_offset = None;
            }
            Err(GuiServiceError::TimedOut { cancellation_id }) => {
                self.active_cancellation_id = Some(cancellation_id);
                self.search_issue = Some(GuiSearchIssue::Cancelled);
            }
            Err(error) => {
                self.search_issue = Some(search_issue_from_service_error(error));
                self.search_results.clear();
                self.selected_result = None;
                self.next_offset = None;
            }
        }
        self.is_searching = false;
        self.active_cancellation_id = None;
    }

    pub fn cancel_search<C: GuiIpcClient + ?Sized>(&mut self, client: &mut C) {
        if let Some(cancellation_id) = self.active_cancellation_id.take() {
            let _ = client.send(IpcRequest::Cancel(CancelRequest { cancellation_id }));
        }
        self.is_searching = false;
        self.search_issue = Some(GuiSearchIssue::Cancelled);
    }

    pub fn set_search_text(&mut self, value: impl Into<String>) {
        self.search_text = value.into();
    }

    #[must_use]
    pub fn search_text(&self) -> &str {
        &self.search_text
    }

    #[must_use]
    pub fn status(&self) -> Option<&GuiStatus> {
        self.status.as_ref()
    }

    #[must_use]
    pub fn volumes(&self) -> &[VolumeStatus] {
        &self.volumes
    }

    #[must_use]
    pub fn folder_roots(&self) -> &[FolderRootStatus] {
        &self.folder_roots
    }

    #[must_use]
    pub fn folder_root_issue(&self) -> Option<&str> {
        self.folder_root_issue.as_deref()
    }

    #[must_use]
    pub fn service_issue(&self) -> Option<&GuiServiceIssue> {
        self.service_issue.as_ref()
    }

    #[must_use]
    pub fn search_issue(&self) -> Option<&GuiSearchIssue> {
        self.search_issue.as_ref()
    }

    #[must_use]
    pub fn search_results(&self) -> &[GuiSearchResult] {
        &self.search_results
    }

    #[must_use]
    pub const fn next_offset(&self) -> Option<usize> {
        self.next_offset
    }

    #[must_use]
    pub const fn is_searching(&self) -> bool {
        self.is_searching
    }

    #[must_use]
    pub const fn should_show_metadata_warning(&self) -> bool {
        !self.metadata_warning_accepted
    }

    pub fn accept_metadata_warning(&mut self) {
        self.metadata_warning_accepted = true;
        self.persist_gui_preferences();
    }

    pub fn set_sort(&mut self, column: GuiSortColumn, direction: SortDirection) {
        self.sort = Some((column, direction));
        self.apply_sort();
        self.persist_gui_preferences();
    }

    pub fn set_panel(&mut self, panel: GuiPanel) {
        self.panel = panel;
        self.persist_gui_preferences();
    }

    #[must_use]
    pub const fn panel(&self) -> GuiPanel {
        self.panel
    }

    #[must_use]
    pub const fn sort(&self) -> Option<(GuiSortColumn, SortDirection)> {
        self.sort
    }

    #[must_use]
    pub const fn is_metadata_warning_accepted(&self) -> bool {
        self.metadata_warning_accepted
    }

    pub fn set_window_geometry(&mut self, geometry: Option<WindowGeometry>) {
        self.window_geometry = geometry;
        self.persist_gui_preferences();
    }

    #[must_use]
    pub const fn window_geometry(&self) -> Option<WindowGeometry> {
        self.window_geometry
    }

    pub fn set_result_column_visible(&mut self, column: GuiResultColumn, visible: bool) {
        if let Some(preference) = self
            .result_columns
            .iter_mut()
            .find(|preference| preference.column() == column)
        {
            *preference = GuiResultColumnPreference::new(column, visible, preference.width());
            self.persist_gui_preferences();
        }
    }

    pub fn set_result_column_width(&mut self, column: GuiResultColumn, width: u32) {
        if width == 0 {
            return;
        }
        if let Some(preference) = self
            .result_columns
            .iter_mut()
            .find(|preference| preference.column() == column)
        {
            *preference = GuiResultColumnPreference::new(column, preference.is_visible(), width);
            self.persist_gui_preferences();
        }
    }

    #[must_use]
    pub fn result_column_is_visible(&self, column: GuiResultColumn) -> bool {
        self.result_columns
            .iter()
            .find(|preference| preference.column() == column)
            .is_some_and(GuiResultColumnPreference::is_visible)
    }

    #[must_use]
    pub fn result_column_width(&self, column: GuiResultColumn) -> Option<u32> {
        self.result_columns
            .iter()
            .find(|preference| preference.column() == column)
            .map(GuiResultColumnPreference::width)
    }

    pub fn set_profile_path(&mut self, value: impl Into<String>) {
        self.profile_path = value.into();
    }

    pub fn load_default_profile_if_available(&mut self) {
        if !self.profile_path.trim().is_empty() {
            return;
        }
        let Some(local_app_data_root) = std::env::var_os("LOCALAPPDATA") else {
            return;
        };
        self.load_default_profile_from(local_app_data_root);
    }

    pub fn load_default_profile_from(&mut self, local_app_data_root: impl AsRef<Path>) {
        if !self.profile_path.trim().is_empty() {
            return;
        }
        let Ok(path) = default_profile_path(local_app_data_root) else {
            return;
        };
        self.profile_path = path.to_string_lossy().into_owned();
        if path.is_file() {
            self.load_profile();
        }
    }

    #[must_use]
    pub fn profile_path(&self) -> &str {
        &self.profile_path
    }

    pub fn load_profile(&mut self) {
        self.profile_issue = None;
        match read_gui_profile(&self.profile_path) {
            Ok(profile) => self.apply_profile(&profile),
            Err(issue) => self.profile_issue = Some(issue),
        }
    }

    pub fn save_current_search_filter(&mut self, name: impl Into<String>) {
        let name = name.into();
        let query = self.search_text.trim().to_owned();
        if query.is_empty() {
            self.profile_issue = Some(GuiProfileIssue {
                message: "enter a search query before saving a filter".to_owned(),
            });
            return;
        }

        let Some(mut profile) = self.profile_for_write() else {
            return;
        };
        profile.add_saved_filter(SavedFilter::new(name, query));
        self.write_and_apply_profile(&profile);
    }

    pub fn save_bookmark(&mut self, name: impl Into<String>, path: impl Into<String>) {
        let Some(mut profile) = self.profile_for_write() else {
            return;
        };
        profile.add_bookmark(Bookmark::new(name, path));
        self.write_and_apply_profile(&profile);
    }

    #[must_use]
    pub fn profile_issue(&self) -> Option<&GuiProfileIssue> {
        self.profile_issue.as_ref()
    }

    #[must_use]
    pub fn saved_filters(&self) -> &[GuiSavedFilter] {
        &self.saved_filters
    }

    #[must_use]
    pub fn bookmarks(&self) -> &[GuiBookmark] {
        &self.bookmarks
    }

    pub fn mark_search_in_progress_for_test(&mut self, cancellation_id: impl Into<String>) {
        self.active_cancellation_id = Some(cancellation_id.into());
        self.is_searching = true;
    }

    fn profile_for_write(&mut self) -> Option<UserProfile> {
        self.profile_issue = None;
        if self.profile_path.trim().is_empty() {
            self.profile_issue = Some(GuiProfileIssue {
                message: "choose a profile file before loading or saving".to_owned(),
            });
            return None;
        }

        match fs::read_to_string(&self.profile_path) {
            Ok(input) => match UserProfile::from_project_text(&input) {
                Ok(profile) => Some(profile),
                Err(error) => {
                    self.profile_issue = Some(GuiProfileIssue {
                        message: format!("decode profile failed: {error}"),
                    });
                    None
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                Some(UserProfile::new(UserProfileSettings::history_disabled()))
            }
            Err(error) => {
                self.profile_issue = Some(GuiProfileIssue {
                    message: format!("read profile failed: {error}"),
                });
                None
            }
        }
    }

    fn write_and_apply_profile(&mut self, profile: &UserProfile) {
        self.profile_issue = None;
        match write_gui_profile(&self.profile_path, profile) {
            Ok(()) => self.apply_profile(profile),
            Err(issue) => self.profile_issue = Some(issue),
        }
    }

    fn apply_profile(&mut self, profile: &UserProfile) {
        self.saved_filters = profile
            .saved_filters()
            .iter()
            .map(|filter| GuiSavedFilter {
                name: filter.name().to_owned(),
                query: filter.query().to_owned(),
            })
            .collect();
        self.bookmarks = profile
            .bookmarks()
            .iter()
            .map(|bookmark| GuiBookmark {
                name: bookmark.name().to_owned(),
                path: bookmark.path().to_owned(),
            })
            .collect();
        let preferences = profile.gui_preferences();
        self.panel = gui_panel_from_preference(preferences.panel());
        self.window_geometry = preferences.window_geometry();
        self.sort = preferences.sort().map(gui_sort_from_preference);
        self.result_columns = preferences.result_columns().to_vec();
        self.metadata_warning_accepted = preferences.is_metadata_warning_accepted();
        self.apply_sort();
    }

    fn persist_gui_preferences(&mut self) {
        if self.profile_path.trim().is_empty() {
            return;
        }
        let Some(mut profile) = self.profile_for_write() else {
            return;
        };
        profile.set_gui_preferences(self.gui_preferences());
        self.write_and_apply_profile(&profile);
    }

    fn gui_preferences(&self) -> GuiPreferences {
        GuiPreferences::new(
            gui_panel_to_preference(self.panel),
            self.window_geometry,
            self.sort.map(gui_sort_to_preference),
            self.result_columns.clone(),
            self.metadata_warning_accepted,
        )
    }

    fn next_cancellation_id(&mut self) -> String {
        let id = format!("gui-search-{}", self.next_search_number);
        self.next_search_number += 1;
        id
    }

    fn apply_sort(&mut self) {
        let Some((column, direction)) = self.sort else {
            return;
        };
        // Sorting moves rows, so the highlight has to follow the selected
        // file rather than staying on its old row index.
        let selected_path = self.selected_result_path().map(ToOwned::to_owned);
        self.search_results.sort_by(|left, right| {
            let ordering = match column {
                GuiSortColumn::Name => left.name.cmp(&right.name),
                GuiSortColumn::Path => left.path.cmp(&right.path),
            };
            match direction {
                SortDirection::Ascending => ordering,
                SortDirection::Descending => ordering.reverse(),
            }
        });
        if let Some(path) = selected_path {
            self.selected_result = self
                .search_results
                .iter()
                .position(|result| result.path == path);
        }
    }
}

#[derive(Clone, Copy)]
enum FolderRootActionKind {
    Add,
    Remove,
    Rebuild,
}

fn read_gui_profile(path: &str) -> Result<UserProfile, GuiProfileIssue> {
    if path.trim().is_empty() {
        return Err(GuiProfileIssue {
            message: "choose a profile file before loading or saving".to_owned(),
        });
    }
    let input = fs::read_to_string(path).map_err(|error| GuiProfileIssue {
        message: format!("read profile failed: {error}"),
    })?;
    UserProfile::from_project_text(&input).map_err(|error| GuiProfileIssue {
        message: format!("decode profile failed: {error}"),
    })
}

fn write_gui_profile(path: &str, profile: &UserProfile) -> Result<(), GuiProfileIssue> {
    if path.trim().is_empty() {
        return Err(GuiProfileIssue {
            message: "choose a profile file before loading or saving".to_owned(),
        });
    }
    if let Some(parent) = Path::new(path).parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|error| GuiProfileIssue {
                message: format!("create profile directory failed: {error}"),
            })?;
        }
    }
    AtomicFile::new(path, AllowOverwrite)
        .write(|file| file.write_all(profile.to_project_text().as_bytes()))
        .map_err(|error| GuiProfileIssue {
            message: format!("atomically write profile failed: {error}"),
        })
}

fn gui_panel_from_preference(preference: GuiPanelPreference) -> GuiPanel {
    match preference {
        GuiPanelPreference::Search => GuiPanel::Search,
        GuiPanelPreference::Settings => GuiPanel::Settings,
        GuiPanelPreference::Diagnostics => GuiPanel::Diagnostics,
    }
}

fn gui_panel_to_preference(panel: GuiPanel) -> GuiPanelPreference {
    match panel {
        GuiPanel::Search => GuiPanelPreference::Search,
        GuiPanel::Settings => GuiPanelPreference::Settings,
        GuiPanel::Diagnostics => GuiPanelPreference::Diagnostics,
    }
}

fn gui_sort_from_preference(preference: GuiSortPreference) -> (GuiSortColumn, SortDirection) {
    (
        match preference.column() {
            GuiSortColumnPreference::Name => GuiSortColumn::Name,
            GuiSortColumnPreference::Path => GuiSortColumn::Path,
        },
        match preference.direction() {
            SortDirectionPreference::Ascending => SortDirection::Ascending,
            SortDirectionPreference::Descending => SortDirection::Descending,
        },
    )
}

fn gui_sort_to_preference(
    (column, direction): (GuiSortColumn, SortDirection),
) -> GuiSortPreference {
    GuiSortPreference::new(
        match column {
            GuiSortColumn::Name => GuiSortColumnPreference::Name,
            GuiSortColumn::Path => GuiSortColumnPreference::Path,
        },
        match direction {
            SortDirection::Ascending => SortDirectionPreference::Ascending,
            SortDirection::Descending => SortDirectionPreference::Descending,
        },
    )
}

fn gui_result_column_label(column: GuiResultColumn) -> &'static str {
    match column {
        GuiResultColumn::Name => "Name",
        GuiResultColumn::Path => "Path",
        GuiResultColumn::Size => "Size",
        GuiResultColumn::Modified => "Modified",
        GuiResultColumn::Kind => "Kind",
        GuiResultColumn::Source => "Source",
    }
}

fn window_geometry_from_egui_rect(rect: egui::Rect) -> Option<WindowGeometry> {
    if !rect.min.x.is_finite()
        || !rect.min.y.is_finite()
        || !rect.width().is_finite()
        || !rect.height().is_finite()
        || rect.width() < 1.0
        || rect.height() < 1.0
    {
        return None;
    }
    let x = rect.min.x.round();
    let y = rect.min.y.round();
    let width = rect.width().round();
    let height = rect.height().round();
    if x < i32::MIN as f32
        || x > i32::MAX as f32
        || y < i32::MIN as f32
        || y > i32::MAX as f32
        || width > u32::MAX as f32
        || height > u32::MAX as f32
    {
        return None;
    }
    Some(WindowGeometry::new(
        x as i32,
        y as i32,
        width as u32,
        height as u32,
    ))
}

fn negotiate<C: GuiIpcClient + ?Sized>(client: &mut C) -> Result<(), IpcResponseOrServiceError> {
    match client.send(IpcRequest::Negotiate {
        client_min_version: CURRENT_PROTOCOL_VERSION,
        client_max_version: CURRENT_PROTOCOL_VERSION,
    }) {
        Ok(IpcResponse::Negotiated { version }) if version == CURRENT_PROTOCOL_VERSION => Ok(()),
        Ok(response) => Err(IpcResponseOrServiceError::Response(response)),
        Err(error) => Err(IpcResponseOrServiceError::Service(error)),
    }
}

/// Sends a request only after the GUI protocol negotiation succeeds.
pub fn send_request_after_negotiation<C: GuiIpcClient + ?Sized>(
    client: &mut C,
    request: IpcRequest,
) -> Result<IpcResponse, GuiServiceError> {
    match negotiate(client) {
        Ok(()) => client.send(request),
        Err(IpcResponseOrServiceError::Service(error)) => Err(error),
        Err(IpcResponseOrServiceError::Response(_)) => Err(GuiServiceError::transport(
            "service rejected protocol negotiation",
        )),
    }
}

enum IpcResponseOrServiceError {
    Response(IpcResponse),
    Service(GuiServiceError),
}

fn service_issue_from_error_response(error: IpcResponseOrServiceError) -> GuiServiceIssue {
    match error {
        IpcResponseOrServiceError::Response(IpcResponse::Error { code, message }) => {
            service_issue_from_ipc_error(code, message)
        }
        IpcResponseOrServiceError::Response(IpcResponse::Negotiated { version }) => {
            GuiServiceIssue::UnsupportedVersion {
                message: format!("service negotiated unsupported protocol version {version}"),
            }
        }
        IpcResponseOrServiceError::Response(_) => GuiServiceIssue::UnexpectedResponse {
            message: "service returned an unexpected negotiation response".to_owned(),
        },
        IpcResponseOrServiceError::Service(error) => service_issue_from_service_error(error),
    }
}

fn service_issue_from_ipc_error(code: IpcErrorCode, message: String) -> GuiServiceIssue {
    match code {
        IpcErrorCode::UnsupportedVersion => GuiServiceIssue::UnsupportedVersion { message },
        IpcErrorCode::PermissionDenied => GuiServiceIssue::PermissionDenied { message },
        IpcErrorCode::Overloaded => GuiServiceIssue::ServiceUnavailable { message },
        _ => GuiServiceIssue::UnexpectedResponse { message },
    }
}

fn service_issue_from_service_error(error: GuiServiceError) -> GuiServiceIssue {
    match error {
        GuiServiceError::ServiceUnavailable { message } => GuiServiceIssue::ServiceUnavailable {
            message: format!("service unavailable: {message}; start the FFinder service and retry"),
        },
        GuiServiceError::Transport { message } => GuiServiceIssue::Transport { message },
        GuiServiceError::TimedOut { .. } => GuiServiceIssue::Transport {
            message: "request timed out".to_owned(),
        },
    }
}

fn folder_root_action_error(action: &str, error: IpcResponseOrServiceError) -> String {
    match error {
        IpcResponseOrServiceError::Response(IpcResponse::Error { code, message }) => {
            folder_root_ipc_error(action, code, message)
        }
        IpcResponseOrServiceError::Response(_) => format!(
            "could not {action} folder root: service negotiation failed; reconnect, refresh the root list, and retry"
        ),
        IpcResponseOrServiceError::Service(error) => folder_root_service_error(action, error),
    }
}

fn folder_root_ipc_error(action: &str, code: IpcErrorCode, message: String) -> String {
    match code {
        IpcErrorCode::AlreadyExists | IpcErrorCode::NotFound | IpcErrorCode::InvalidQuery => {
            format!(
                "could not {action} folder root: {message}; refresh the root list, correct the input, and retry"
            )
        }
        IpcErrorCode::PermissionDenied => {
            format!(
                "could not {action} folder root: {message}; verify service permissions and retry"
            )
        }
        _ => {
            format!("could not {action} folder root: {message}; reconnect to the service and retry")
        }
    }
}

fn folder_root_service_error(action: &str, error: GuiServiceError) -> String {
    match error {
        GuiServiceError::ServiceUnavailable { message } => format!(
            "could not {action} folder root: service unavailable: {message}; reconnect and retry"
        ),
        GuiServiceError::Transport { message } => {
            format!("could not {action} folder root: {message}; reconnect and retry")
        }
        GuiServiceError::TimedOut { .. } => {
            format!("could not {action} folder root: request timed out; reconnect and retry")
        }
    }
}

fn search_issue_from_error_response(error: IpcResponseOrServiceError) -> GuiSearchIssue {
    match error {
        IpcResponseOrServiceError::Response(IpcResponse::Error { code, message }) => {
            search_issue_from_ipc_error(code, message)
        }
        IpcResponseOrServiceError::Response(_) => GuiSearchIssue::UnexpectedResponse {
            message: "service returned an unexpected negotiation response".to_owned(),
        },
        IpcResponseOrServiceError::Service(error) => search_issue_from_service_error(error),
    }
}

fn search_issue_from_ipc_error(code: IpcErrorCode, message: String) -> GuiSearchIssue {
    match code {
        IpcErrorCode::InvalidQuery
        | IpcErrorCode::PageLimitExceeded
        | IpcErrorCode::RequestTooLarge => GuiSearchIssue::InvalidQuery { message },
        IpcErrorCode::PermissionDenied => GuiSearchIssue::PermissionDenied { message },
        IpcErrorCode::SearchCancelled | IpcErrorCode::CancellationNotFound => {
            GuiSearchIssue::Cancelled
        }
        IpcErrorCode::UnsupportedVersion | IpcErrorCode::MalformedMessage => {
            GuiSearchIssue::Transport { message }
        }
        IpcErrorCode::Overloaded => GuiSearchIssue::ServiceUnavailable { message },
        IpcErrorCode::AlreadyExists | IpcErrorCode::NotFound => {
            GuiSearchIssue::UnexpectedResponse { message }
        }
    }
}

fn search_issue_from_service_error(error: GuiServiceError) -> GuiSearchIssue {
    match error {
        GuiServiceError::ServiceUnavailable { message } => GuiSearchIssue::ServiceUnavailable {
            message: format!("service unavailable: {message}; start the FFinder service and retry"),
        },
        GuiServiceError::Transport { message } => GuiSearchIssue::Transport { message },
        GuiServiceError::TimedOut { .. } => GuiSearchIssue::Cancelled,
    }
}

fn row_to_gui_result(row: &ffinder_query_engine::SearchResultRow) -> GuiSearchResult {
    GuiSearchResult {
        name: display_name_from_path(row.path()),
        path: row.path().to_owned(),
        size_text: "unknown".to_owned(),
        modified_text: "unknown".to_owned(),
        kind_text: "unknown".to_owned(),
        source_text: source_text(row.source()),
    }
}

fn source_text(source: &SearchResultSource) -> String {
    match source {
        SearchResultSource::Unknown => "unknown".to_owned(),
        SearchResultSource::Volume { root } => root.clone(),
        SearchResultSource::FolderRoot { id } => id.clone(),
    }
}

fn display_name_from_path(path: &str) -> String {
    path.rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(path)
        .to_owned()
}

fn map_transport_error(error: PipeTransportError) -> GuiServiceError {
    match error.code() {
        PipeTransportErrorCode::Win32 | PipeTransportErrorCode::UnsupportedPlatform => {
            GuiServiceError::service_unavailable(format!("{error:?}"))
        }
        _ => GuiServiceError::transport(format!("{error:?}")),
    }
}

pub struct FFinderGuiApp {
    state: FFinderGuiState,
    client: Box<dyn GuiIpcClient>,
    folder_root_id: String,
    folder_root_path: String,
    profile_filter_name: String,
    profile_bookmark_name: String,
    profile_bookmark_path: String,
    last_refresh_attempt: Option<std::time::Instant>,
    observed_window_geometry: Option<WindowGeometry>,
}

impl FFinderGuiApp {
    #[must_use]
    pub fn new(client: Box<dyn GuiIpcClient>) -> Self {
        let mut state = FFinderGuiState::new();
        state.load_default_profile_if_available();
        let observed_window_geometry = state.window_geometry();
        Self {
            state,
            client,
            folder_root_id: String::new(),
            folder_root_path: String::new(),
            profile_filter_name: String::new(),
            profile_bookmark_name: String::new(),
            profile_bookmark_path: String::new(),
            last_refresh_attempt: None,
            observed_window_geometry,
        }
    }

    #[must_use]
    pub const fn initial_window_geometry(&self) -> Option<WindowGeometry> {
        self.state.window_geometry()
    }

    /// The tray made the HUD visible again.
    pub const fn on_hud_shown(&mut self) {
        self.state.on_hud_shown();
    }

    /// The tray hid the HUD; state is retained for the next reopen.
    pub const fn on_hud_hidden(&mut self) {
        self.state.on_hud_hidden();
    }

    pub fn refresh_status(&mut self) {
        self.last_refresh_attempt = Some(std::time::Instant::now());
        self.state
            .refresh_status_and_folder_roots(self.client.as_mut());
    }

    /// Auto-retry: while the service is unavailable (or never contacted),
    /// refresh on the state's backoff schedule instead of waiting for a
    /// manual click.
    fn drive_auto_retry(&mut self) {
        let due = match self.last_refresh_attempt {
            None => true,
            Some(last) => !self.state.actions_enabled() && self.state.retry_due(last.elapsed()),
        };
        if due {
            self.refresh_status();
        }
    }

    fn render_connection_banner(&self, ui: &mut egui::Ui) {
        if let Some(banner) = self.state.connection_banner() {
            ui.colored_label(egui::Color32::from_rgb(0xC0, 0x60, 0x20), banner);
            if let Some(action) = self.state.connection_next_action() {
                ui.label(action);
            }
            ui.add_space(4.0);
        }
    }

    /// Degraded roots are reported separately from the connection so a single
    /// offline root does not read as a failed service.
    fn render_root_advisories(&self, ui: &mut egui::Ui) {
        let advisories = self.state.root_advisories();
        if advisories.is_empty() {
            return;
        }
        for advisory in advisories {
            ui.colored_label(
                egui::Color32::from_rgb(0xC0, 0x60, 0x20),
                format!("{}: {}", advisory.path, advisory.message),
            );
            ui.label(advisory.next_action);
        }
        ui.add_space(4.0);
    }
}

impl eframe::App for FFinderGuiApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.observe_window_geometry(ctx);
        self.drive_auto_retry();
        egui::TopBottomPanel::top("top_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("FFinder");
                ui.separator();
                if ui
                    .selectable_label(self.state.panel == GuiPanel::Search, "Search")
                    .clicked()
                {
                    self.state.set_panel(GuiPanel::Search);
                }
                if ui
                    .selectable_label(self.state.panel == GuiPanel::Settings, "Settings")
                    .clicked()
                {
                    self.state.set_panel(GuiPanel::Settings);
                }
                if ui
                    .selectable_label(self.state.panel == GuiPanel::Diagnostics, "Diagnostics")
                    .clicked()
                {
                    self.state.set_panel(GuiPanel::Diagnostics);
                }
                ui.separator();
                if ui.button("Refresh").clicked() {
                    self.refresh_status();
                }
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            self.render_connection_banner(ui);
            self.render_root_advisories(ui);
            self.render_metadata_warning(ui);
            match self.state.panel {
                GuiPanel::Search => self.render_search(ui),
                GuiPanel::Settings => self.render_settings(ui),
                GuiPanel::Diagnostics => self.render_diagnostics(ui),
            }
        });

        if !self.state.actions_enabled() {
            // Keep frames coming while disconnected so the auto-retry
            // schedule fires without user interaction.
            ctx.request_repaint_after(std::time::Duration::from_millis(1000));
        }
    }
}

impl FFinderGuiApp {
    fn observe_window_geometry(&mut self, ctx: &egui::Context) {
        let geometry = ctx
            .input(|input| input.viewport().outer_rect)
            .and_then(window_geometry_from_egui_rect);
        let Some(geometry) = geometry else {
            return;
        };
        match self.observed_window_geometry {
            None => self.observed_window_geometry = Some(geometry),
            Some(previous) if previous != geometry => {
                self.observed_window_geometry = Some(geometry);
                self.state.set_window_geometry(Some(geometry));
            }
            Some(_) => {}
        }
    }

    fn render_metadata_warning(&mut self, ui: &mut egui::Ui) {
        if !self.state.should_show_metadata_warning() {
            return;
        }
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.label(SYSTEM_WIDE_METADATA_WARNING);
            if ui.button("Accept").clicked() {
                self.state.accept_metadata_warning();
            }
        });
        ui.add_space(8.0);
    }

    fn render_search(&mut self, ui: &mut egui::Ui) {
        let mut search_box_focused = false;
        ui.horizontal(|ui| {
            let response = ui.add(
                egui::TextEdit::singleline(&mut self.state.search_text)
                    .desired_width(f32::INFINITY),
            );
            if self.state.take_search_focus_request() {
                response.request_focus();
            }
            search_box_focused = response.has_focus();
            let pressed_enter =
                response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            if ui.button("Search").clicked() || pressed_enter {
                self.state.run_search(self.client.as_mut());
            }
            if ui.button("Stop").clicked() {
                self.state.cancel_search(self.client.as_mut());
            }
        });

        self.handle_result_keyboard(ui, search_box_focused);

        if let Some(issue) = &self.state.search_issue {
            ui.colored_label(
                egui::Color32::from_rgb(150, 45, 35),
                search_issue_text(issue),
            );
        }
        if let Some(issue) = &self.state.service_issue {
            ui.colored_label(
                egui::Color32::from_rgb(150, 45, 35),
                service_issue_text(issue),
            );
        }

        ui.horizontal(|ui| {
            ui.label(format!("Results: {}", self.state.search_results.len()));
            if let Some(next_offset) = self.state.next_offset {
                ui.label(format!("Next page: {next_offset}"));
                if ui.button("Load More").clicked() {
                    self.state.load_next_page(self.client.as_mut());
                }
            }
        });

        ui.separator();
        self.render_result_table(ui);
    }

    /// Keyboard-first result actions. Arrow keys always move the highlight;
    /// the activating keys are ignored while the search box has focus so
    /// Enter there still runs the search.
    fn handle_result_keyboard(&mut self, ui: &egui::Ui, search_box_focused: bool) {
        let (down, up, enter, ctrl_enter, ctrl_c) = ui.input(|input| {
            (
                input.key_pressed(egui::Key::ArrowDown),
                input.key_pressed(egui::Key::ArrowUp),
                input.key_pressed(egui::Key::Enter),
                input.key_pressed(egui::Key::Enter) && input.modifiers.command,
                input.key_pressed(egui::Key::C) && input.modifiers.command,
            )
        });
        if down {
            self.state.select_next_result();
        }
        if up {
            self.state.select_previous_result();
        }
        if search_box_focused {
            return;
        }
        let ctx = ui.ctx().clone();
        let mut shell = PlatformGuiShell { ctx: &ctx };
        if ctrl_enter {
            self.state
                .activate_selected_result(&mut shell, GuiResultAction::OpenContainingFolder);
        } else if enter {
            self.state
                .activate_selected_result(&mut shell, GuiResultAction::Open);
        }
        if ctrl_c {
            self.state
                .activate_selected_result(&mut shell, GuiResultAction::CopyPath);
        }
    }

    fn render_result_table(&mut self, ui: &mut egui::Ui) {
        let row_height = 24.0;
        let columns: Vec<_> = self
            .state
            .result_columns
            .iter()
            .copied()
            .filter(GuiResultColumnPreference::is_visible)
            .collect();
        let mut table = TableBuilder::new(ui).striped(true).resizable(true);
        for column in &columns {
            table = table.column(Column::initial(column.width() as f32).at_least(70.0));
        }
        table = table.column(Column::initial(170.0).at_least(150.0));
        table
            .header(row_height, |mut header| {
                for column in &columns {
                    header.col(|ui| match column.column() {
                        GuiResultColumn::Name => {
                            if ui.button("Name").clicked() {
                                self.state
                                    .set_sort(GuiSortColumn::Name, SortDirection::Ascending);
                            }
                        }
                        GuiResultColumn::Path => {
                            if ui.button("Path").clicked() {
                                self.state
                                    .set_sort(GuiSortColumn::Path, SortDirection::Ascending);
                            }
                        }
                        GuiResultColumn::Size => {
                            ui.strong("Size");
                        }
                        GuiResultColumn::Modified => {
                            ui.strong("Modified");
                        }
                        GuiResultColumn::Kind => {
                            ui.strong("Kind");
                        }
                        GuiResultColumn::Source => {
                            ui.strong("Source");
                        }
                    });
                }
                header.col(|ui| {
                    ui.strong("Actions");
                });
            })
            .body(|body| {
                body.rows(row_height, self.state.search_results.len(), |mut row| {
                    let index = row.index();
                    row.set_selected(self.state.selected_result() == Some(index));
                    let result = &self.state.search_results[index];
                    for column in &columns {
                        row.col(|ui| {
                            match column.column() {
                                GuiResultColumn::Name => ui.label(&result.name),
                                GuiResultColumn::Path => ui.label(&result.path),
                                GuiResultColumn::Size => ui.label(&result.size_text),
                                GuiResultColumn::Modified => ui.label(&result.modified_text),
                                GuiResultColumn::Kind => ui.label(&result.kind_text),
                                GuiResultColumn::Source => ui.label(&result.source_text),
                            };
                        });
                    }
                    row.col(|ui| {
                        // Mouse actions select the row first, so they run
                        // through exactly the same path as the keyboard.
                        let ctx = ui.ctx().clone();
                        let mut shell = PlatformGuiShell { ctx: &ctx };
                        if ui.button("Open").clicked() {
                            self.state.select_result(index);
                            self.state
                                .activate_selected_result(&mut shell, GuiResultAction::Open);
                        }
                        if ui.button("Folder").clicked() {
                            self.state.select_result(index);
                            self.state.activate_selected_result(
                                &mut shell,
                                GuiResultAction::OpenContainingFolder,
                            );
                        }
                        if ui.button("Copy").clicked() {
                            self.state.select_result(index);
                            self.state
                                .activate_selected_result(&mut shell, GuiResultAction::CopyPath);
                        }
                    });
                });
            });
        if let Some(issue) = &self.state.last_action_issue {
            ui.colored_label(egui::Color32::from_rgb(150, 45, 35), issue);
        }
    }

    fn render_settings(&mut self, ui: &mut egui::Ui) {
        ui.heading("Indexed Volumes");
        if self.state.volumes.is_empty() {
            ui.label("No indexed volumes reported by the service.");
        }
        for volume in &self.state.volumes {
            ui.horizontal(|ui| {
                ui.label(&volume.root);
                ui.label(format!("{:?}", volume.freshness));
                if let Some(reason) = &volume.dirty_reason {
                    ui.label(reason);
                }
            });
        }
        ui.separator();
        ui.heading("Folder Roots");
        ui.label("Manage configured roots through the connected FFinder service.");
        let actions_enabled = self.state.actions_enabled();
        if ui
            .add_enabled(actions_enabled, egui::Button::new("Refresh Folder Roots"))
            .clicked()
        {
            self.state.refresh_folder_roots(self.client.as_mut());
        }
        ui.add_enabled_ui(actions_enabled, |ui| {
            ui.horizontal(|ui| {
                ui.label("Root ID");
                ui.add(egui::TextEdit::singleline(&mut self.folder_root_id).desired_width(130.0));
                ui.label("Folder path");
                ui.add(
                    egui::TextEdit::singleline(&mut self.folder_root_path)
                        .desired_width(f32::INFINITY),
                );
                if ui.button("Add Folder Root").clicked() {
                    self.state.add_folder_root(
                        self.client.as_mut(),
                        self.folder_root_id.clone(),
                        self.folder_root_path.clone(),
                    );
                }
            });
        });
        if !actions_enabled {
            ui.label("Reconnect to the service before managing folder roots.");
        }
        if let Some(issue) = self.state.folder_root_issue() {
            ui.colored_label(egui::Color32::from_rgb(150, 45, 35), issue);
        }
        if self.state.folder_roots.is_empty() {
            ui.label("No folder roots reported by the service.");
        }
        for root in self.state.folder_roots.clone() {
            ui.horizontal(|ui| {
                ui.label(&root.id);
                ui.label(&root.path);
                ui.label(format!("{:?}", root.freshness));
                if let Some(detail) = &root.detail {
                    ui.label(detail);
                }
                if ui
                    .add_enabled(actions_enabled, egui::Button::new("Rebuild Root"))
                    .clicked()
                {
                    self.state
                        .rebuild_folder_root(self.client.as_mut(), root.id.clone());
                }
                if ui
                    .add_enabled(actions_enabled, egui::Button::new("Remove Root"))
                    .clicked()
                {
                    self.state
                        .remove_folder_root(self.client.as_mut(), root.id.clone());
                }
            });
        }
        ui.separator();
        self.render_profile_settings(ui);
    }

    fn render_profile_settings(&mut self, ui: &mut egui::Ui) {
        ui.heading("Local Profile");
        ui.horizontal(|ui| {
            ui.label("File");
            ui.add(
                egui::TextEdit::singleline(&mut self.state.profile_path)
                    .desired_width(f32::INFINITY),
            );
            if ui.button("Load").clicked() {
                self.state.load_profile();
            }
        });
        if let Some(issue) = &self.state.profile_issue {
            ui.colored_label(egui::Color32::from_rgb(150, 45, 35), &issue.message);
        }

        ui.horizontal(|ui| {
            ui.label("Filter");
            ui.add(egui::TextEdit::singleline(&mut self.profile_filter_name).desired_width(180.0));
            if ui.button("Save Current Search").clicked() {
                self.state
                    .save_current_search_filter(self.profile_filter_name.clone());
            }
        });

        ui.horizontal(|ui| {
            ui.label("Bookmark");
            ui.add(
                egui::TextEdit::singleline(&mut self.profile_bookmark_name).desired_width(150.0),
            );
            ui.add(
                egui::TextEdit::singleline(&mut self.profile_bookmark_path)
                    .desired_width(f32::INFINITY),
            );
            if ui.button("Save").clicked() {
                self.state.save_bookmark(
                    self.profile_bookmark_name.clone(),
                    self.profile_bookmark_path.clone(),
                );
            }
        });

        ui.label(format!("Saved filters: {}", self.state.saved_filters.len()));
        let filters = self.state.saved_filters.clone();
        for filter in filters {
            ui.horizontal(|ui| {
                if ui.button("Use").clicked() {
                    self.state.set_search_text(filter.query.clone());
                    self.state.set_panel(GuiPanel::Search);
                }
                ui.label(filter.name);
                ui.label(filter.query);
            });
        }

        ui.label(format!("Bookmarks: {}", self.state.bookmarks.len()));
        for bookmark in &self.state.bookmarks {
            ui.horizontal(|ui| {
                ui.label(&bookmark.name);
                ui.label(&bookmark.path);
            });
        }

        ui.separator();
        ui.heading("Result Columns");
        let columns = self.state.result_columns.clone();
        for preference in columns {
            let column = preference.column();
            let mut visible = preference.is_visible();
            let mut width = preference.width();
            ui.horizontal(|ui| {
                if ui
                    .checkbox(&mut visible, gui_result_column_label(column))
                    .changed()
                {
                    self.state.set_result_column_visible(column, visible);
                }
                if ui
                    .add(
                        egui::DragValue::new(&mut width)
                            .range(70..=1_000)
                            .prefix("width "),
                    )
                    .changed()
                {
                    self.state.set_result_column_width(column, width);
                }
            });
        }
    }

    fn render_diagnostics(&mut self, ui: &mut egui::Ui) {
        ui.heading("Service");
        if let Some(status) = &self.state.status {
            ui.label(format!("Health: {:?}", status.health));
            ui.label(format!(
                "Generation: {}",
                status
                    .generation
                    .map(|generation| generation.get().to_string())
                    .unwrap_or_else(|| "none".to_owned())
            ));
            ui.label(format!("Client SID: {}", status.client_sid));
        } else {
            ui.label("No status loaded.");
        }
        if let Some(issue) = &self.state.service_issue {
            ui.colored_label(
                egui::Color32::from_rgb(150, 45, 35),
                service_issue_text(issue),
            );
        }
        ui.separator();
        ui.heading("Folder Roots");
        ui.label(format!(
            "Configured roots: {}",
            self.state.folder_roots.len()
        ));
    }
}

/// The real shell boundary: Explorer for open/reveal, the egui clipboard for
/// copy. Errors are returned so the GUI can show them instead of failing
/// silently.
struct PlatformGuiShell<'a> {
    ctx: &'a egui::Context,
}

impl GuiShell for PlatformGuiShell<'_> {
    fn open_file(&mut self, path: &str) -> Result<(), String> {
        platform_open_file(path)
    }

    fn open_containing_folder(&mut self, path: &str) -> Result<(), String> {
        platform_open_containing_folder(path)
    }

    fn copy_text(&mut self, text: &str) -> Result<(), String> {
        self.ctx.copy_text(text.to_owned());
        Ok(())
    }
}

fn service_issue_text(issue: &GuiServiceIssue) -> &str {
    match issue {
        GuiServiceIssue::ServiceUnavailable { message }
        | GuiServiceIssue::RebuildRequired { message }
        | GuiServiceIssue::StaleIndex { message }
        | GuiServiceIssue::UnsupportedVersion { message }
        | GuiServiceIssue::UnexpectedResponse { message }
        | GuiServiceIssue::PermissionDenied { message }
        | GuiServiceIssue::Transport { message } => message,
    }
}

fn search_issue_text(issue: &GuiSearchIssue) -> &str {
    match issue {
        GuiSearchIssue::InvalidQuery { message }
        | GuiSearchIssue::PermissionDenied { message }
        | GuiSearchIssue::ServiceUnavailable { message }
        | GuiSearchIssue::UnexpectedResponse { message }
        | GuiSearchIssue::Transport { message } => message,
        GuiSearchIssue::Cancelled => "search cancelled",
    }
}

fn platform_open_file(path: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        Command::new("explorer")
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|error| format!("open failed: {error}"))
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err("open is only implemented for Windows".to_owned())
    }
}

fn platform_open_containing_folder(path: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        Command::new("explorer")
            .arg(format!("/select,{path}"))
            .spawn()
            .map(|_| ())
            .map_err(|error| format!("open folder failed: {error}"))
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err("open folder is only implemented for Windows".to_owned())
    }
}

/// Runs the plain-window GUI app (previous `ffinder-gui.exe` behavior).
pub fn run_gui_app() -> eframe::Result {
    let client: Box<dyn GuiIpcClient> = match RealGuiIpcClient::default_local_service() {
        Ok(client) => Box::new(client),
        Err(error) => Box::new(StartupErrorClient { error }),
    };
    let app = FFinderGuiApp::new(client);
    let mut viewport = egui::ViewportBuilder::default();
    if let Some(geometry) = app.initial_window_geometry() {
        viewport = viewport
            .with_position([geometry.x() as f32, geometry.y() as f32])
            .with_inner_size([geometry.width() as f32, geometry.height() as f32]);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native("FFinder", options, Box::new(move |_cc| Ok(Box::new(app))))
}

struct StartupErrorClient {
    error: GuiServiceError,
}

impl GuiIpcClient for StartupErrorClient {
    fn send(
        &mut self,
        _request: ffinder_ipc::IpcRequest,
    ) -> Result<ffinder_ipc::IpcResponse, GuiServiceError> {
        Err(self.error.clone())
    }
}
