//! GUI state and eframe application boundary for FFinder.

#![forbid(unsafe_code)]

use std::{fs, io::Write, path::Path, process::Command};

mod actions;
mod activity;
mod archives;
mod candidates;
mod change_plan;
pub use change_plan::*;
mod cleanup;
mod compare;
mod content;
mod conversion;
mod duplicates;
mod explorer;
mod files;
mod index_controls;
mod launcher;
mod layout_save;
mod locks;
pub use locks::{LockHolder, LockReport};
mod navigation;
mod preview;
mod recent;
mod reindex;
mod rename;
mod search_view;
mod settings_view;
mod setup;
mod shelf;
mod shortcut;
mod similar;
mod space;
mod space_map;
mod startup;
mod tags;
mod theme;
mod tools;
mod trends;
mod updates;

pub use actions::{
    ArchiveIntegrityReport, ArchiveListing, ArchiveMember, ConversionKind, ConversionSummary,
    DocumentExtraction, ExtractionStatus, FileActions, ImageFingerprint, IntegrityStatus,
    LaunchAppEntry, Picture, Seen, ShortcutStatus,
};
use atomicwrites::{AllowOverwrite, AtomicFile};
use eframe::egui;
use egui_extras::{Column, TableBuilder};
pub use explorer::explorer_query;
use ffinder_core_model::SnapshotGeneration;
use ffinder_ipc::{
    CURRENT_PROTOCOL_VERSION, CacheAction, CancelRequest, ClientIdentity, FolderRootFreshness,
    FolderRootStatus, IpcErrorCode, IpcRequest, IpcResponse, NamedPipeName, NamedPipeTransport,
    PageSpec, PipeTransportError, PipeTransportErrorCode, SearchRequest, ServiceHealth,
    StatusResponse, VolumeFreshness, VolumeStatus,
};
use ffinder_query_engine::SortOrder;
pub use ffinder_user_profile::FileStamp;
use ffinder_user_profile::{
    Bookmark, GuiPanelPreference, GuiPreferences, GuiResultColumn, GuiResultColumnPreference,
    GuiSortColumnPreference, GuiSortPreference, SavedFilter, SortDirectionPreference, UserProfile,
    UserProfileSettings, WindowGeometry, default_profile_path,
};
pub use startup::{ExplorerHandler, StartupHandler, StartupMode};
pub use theme::install_theme;
pub use updates::{UpdateInstaller, system_command};

pub const DEFAULT_PAGE_LIMIT: usize = 50;
/// A larger continuation amortizes sorting when scrolling quickly.
const CONTINUATION_LIMIT: usize = 256;
/// Maximum rows per request for space and duplicate checks.
const MAX_SEARCH_ROWS: usize = 1000;
const LIVE_SEARCH_DELAY: std::time::Duration = std::time::Duration::from_millis(120);
pub const METADATA_PRIVACY_WARNING: &str = "Any app running under your Windows account can search the file and folder names that FFinder knows. Results are not filtered by Windows folder permissions. Settings, under Faster start, controls what is saved on this PC. Do not run FFinder as administrator.";

pub trait GuiIpcClient {
    fn send(&mut self, request: IpcRequest) -> Result<IpcResponse, GuiServiceError>;
    fn send_tracked(
        &mut self,
        request: IpcRequest,
    ) -> Result<(IpcResponse, Option<ffinder_ipc::ServerIdentity>), GuiServiceError> {
        self.send(request).map(|response| (response, None))
    }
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

#[derive(Clone)]
pub struct RealGuiIpcClient {
    pipe_name: NamedPipeName,
}

impl RealGuiIpcClient {
    #[must_use]
    pub fn with_pipe_name(pipe_name: NamedPipeName) -> Self {
        Self { pipe_name }
    }

    pub fn default_local_service() -> Result<Self, GuiServiceError> {
        let pipe_name = NamedPipeName::for_current_user().map_err(|error| {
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

    fn send_tracked(
        &mut self,
        request: IpcRequest,
    ) -> Result<(IpcResponse, Option<ffinder_ipc::ServerIdentity>), GuiServiceError> {
        NamedPipeTransport::send_request_with_server_identity(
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
    pub created_text: String,
    pub kind_text: String,
}

impl GuiSearchResult {
    fn value(&self, column: GuiResultColumn) -> &str {
        match column {
            GuiResultColumn::Name => &self.name,
            GuiResultColumn::Path => &self.path,
            GuiResultColumn::Size => &self.size_text,
            GuiResultColumn::Modified => &self.modified_text,
            GuiResultColumn::Created => &self.created_text,
            GuiResultColumn::Kind => &self.kind_text,
        }
    }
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

pub use ffinder_query_engine::SortField as GuiSortColumn;
const SORT_UP: char = '⏶';
const SORT_DOWN: char = '⏷';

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
    /// What fills a drive. Not remembered for the next start.
    Space,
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
            Self::Stale => "If files are missing, refresh the folder status before rebuilding.",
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
    folder_roots_loaded: bool,
    service_issue: Option<GuiServiceIssue>,
    search_issue: Option<GuiSearchIssue>,
    search_results: Vec<GuiSearchResult>,
    files: Option<files::Files>,
    request_offset: usize,
    result_generation: Option<SnapshotGeneration>,
    next_offset: Option<usize>,
    /// Keep the same ranking if a file is opened between pages.
    search_preferred: Vec<String>,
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
    layout_save: layout_save::LayoutSave,
    connection_state: ConnectionState,
    retry_backoff: std::time::Duration,
    selected_result: Option<usize>,
    marked: actions::Marked,
    recent: recent::Recent,
    /// The words the service used because the typed ones match nothing.
    corrected: Option<String>,
    search_focus_requested: bool,
    /// Opens the window from any program. `None` when turned off.
    shortcut: Option<shortcut::Shortcut>,
    /// Shows disk space as a map instead of bars.
    space_map: bool,
    /// The order of search results. Without one, the best match is first.
    search_sort: Option<(GuiSortColumn, SortDirection)>,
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
            folder_roots_loaded: false,
            service_issue: None,
            search_issue: None,
            search_results: Vec::new(),
            files: None,
            request_offset: 0,
            result_generation: None,
            next_offset: None,
            search_preferred: Vec::new(),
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
            layout_save: layout_save::LayoutSave::default(),
            connection_state: ConnectionState::Connecting,
            retry_backoff: RETRY_BACKOFF_INITIAL,
            selected_result: None,
            marked: actions::Marked::default(),
            recent: recent::Recent::default(),
            corrected: None,
            search_focus_requested: true,
            shortcut: Some(shortcut::Shortcut::default()),
            space_map: false,
            search_sort: None,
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
        self.marked.clear();
        if self.search_results.is_empty() {
            self.selected_result = None;
            return;
        }
        let last = self.search_results.len() - 1;
        self.selected_result = Some(match self.selected_result {
            None => self
                .files
                .as_ref()
                .and_then(|w| w.first_visible?.checked_sub(w.start))
                .filter(|&i| i < self.search_results.len())
                .unwrap_or_default(),
            Some(current) => current.saturating_add(1).min(last),
        });
    }

    /// Moves the highlight up one row, clamping at the first result.
    pub fn select_previous_result(&mut self) {
        self.marked.clear();
        if self.search_results.is_empty() {
            self.selected_result = None;
            return;
        }
        self.selected_result = Some(match self.selected_result {
            None => self
                .files
                .as_ref()
                .and_then(|w| w.first_visible?.checked_sub(w.start))
                .filter(|&i| i < self.search_results.len())
                .unwrap_or_default(),
            Some(current) => current.saturating_sub(1),
        });
    }

    /// Highlights a specific row, ignoring out-of-range indices.
    pub fn select_result(&mut self, index: usize) {
        if index < self.search_results.len() {
            self.marked.clear();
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

    /// The HUD became visible again: put the caret back in the search box so
    /// typing works immediately after a reopen.
    pub const fn on_hud_shown(&mut self) {
        self.panel = GuiPanel::Search;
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

    #[must_use]
    pub fn folder_summary(&self) -> String {
        let total = self.folder_roots.len();
        let offline = self
            .folder_roots
            .iter()
            .filter(|root| root.freshness == FolderRootFreshness::Offline)
            .count();
        let mut summary = if total == 1 {
            "1 location".to_owned()
        } else {
            format!("{total} locations")
        };
        if offline > 0 {
            summary.push_str(&format!("  ·  {offline} offline"));
        }
        if self.folder_roots.iter().any(|r| {
            r.detail
                .as_deref()
                .is_some_and(|text| text.contains("Showing cached results"))
        }) {
            summary.push_str("  ·  Checking cached results");
        }
        summary
    }

    /// Where a result was indexed, as a path instead of an internal name.
    fn location_path(&self, id: &str) -> String {
        self.folder_roots
            .iter()
            .find(|root| root.id == id)
            .map_or_else(|| id.to_owned(), |root| windows_path(&root.path))
    }

    #[must_use]
    pub fn has_completed_search(&self) -> bool {
        self.result_generation.is_some()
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
        if self.has_completed_search() {
            self.clear_results();
            if self.search_issue.is_none() {
                self.search_issue = Some(GuiSearchIssue::ServiceUnavailable {
                    message: "Search will resume when the service reconnects.".into(),
                });
            }
        }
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
            self.folder_roots_loaded = false;
            self.record_connection_failure();
            return;
        }

        self.receive_status(client.send(IpcRequest::Status));
    }

    fn receive_status(&mut self, response: ServiceReply) {
        self.service_issue = None;
        match response {
            Ok(IpcResponse::Status(status)) => {
                self.record_connection_success(status.health);
                self.apply_status(status);
            }
            Ok(IpcResponse::Error { code, message }) => {
                self.service_issue = Some(service_issue_from_ipc_error(code, message));
                if code == IpcErrorCode::PermissionDenied {
                    self.status = None;
                    self.folder_roots_loaded = false;
                    self.record_permission_denied();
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
                self.folder_roots_loaded = false;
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
            self.folder_roots_loaded = false;
            if connection_failed {
                self.record_connection_failure();
            }
            return;
        }

        self.receive_roots(client.send(IpcRequest::FolderRoots));
    }

    fn receive_roots(&mut self, response: ServiceReply) {
        match response {
            Ok(IpcResponse::FolderRoots { roots }) => {
                self.folder_roots = roots;
                self.folder_roots_loaded = true;
                self.folder_root_issue = None;
            }
            Ok(IpcResponse::Error { code, message }) => {
                self.folder_roots_loaded = false;
                self.service_issue = Some(service_issue_from_ipc_error(code, message));
            }
            Ok(_) => {
                self.folder_roots_loaded = false;
                self.service_issue = Some(GuiServiceIssue::UnexpectedResponse {
                    message: "service returned an unexpected folder root response".to_owned(),
                });
            }
            Err(error) => {
                self.service_issue = Some(service_issue_from_service_error(error));
                self.folder_roots.clear();
                self.folder_roots_loaded = false;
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

        let response = client.send(request.clone());
        self.receive_folder_action(request, response);
    }

    fn receive_folder_action(&mut self, request: IpcRequest, response: ServiceReply) {
        let action = match &request {
            IpcRequest::FolderRootAdd { .. } => "add",
            IpcRequest::FolderRootRemove { .. } => "remove",
            IpcRequest::FolderRootRebuild { .. } => "rebuild",
            _ => unreachable!(),
        };
        let (request_kind, requested_id) = match &request {
            IpcRequest::FolderRootAdd { id, .. } => (FolderRootActionKind::Add, id.clone()),
            IpcRequest::FolderRootRemove { id } => (FolderRootActionKind::Remove, id.clone()),
            IpcRequest::FolderRootRebuild { id, .. } => (FolderRootActionKind::Rebuild, id.clone()),
            _ => unreachable!("folder root action must use a folder root request"),
        };

        match (request_kind, response) {
            (FolderRootActionKind::Add, Ok(IpcResponse::FolderRootChanged { root }))
                if root.id == requested_id =>
            {
                self.upsert_folder_root(root)
            }
            (FolderRootActionKind::Remove, Ok(IpcResponse::FolderRootRemoved { id }))
                if id == requested_id =>
            {
                self.folder_roots.retain(|root| root.id != id);
                // The old generation may contain rows from the removed folder.
                // Disarm queued replies as well as the current selection.
                self.active_cancellation_id = None;
                self.is_searching = false;
                self.search_issue = None;
                self.clear_results();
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

    fn begin_search<C: GuiIpcClient + ?Sized>(
        &mut self,
        client: &mut C,
        offset: usize,
    ) -> Option<SearchRequest> {
        if self.active_cancellation_id.is_some() {
            self.cancel_search(client);
        }
        if let Some(issue) = self.local_query_guard() {
            self.search_issue = Some(issue);
            if offset == 0 {
                self.clear_results();
            }
            return None;
        }
        if let Err(issue) = negotiate(client).map_err(search_issue_from_error_response) {
            self.search_issue = Some(issue);
            if offset == 0 {
                self.clear_results();
            }
            return None;
        }
        if offset == 0 {
            self.clear_results();
        }
        Some(self.prepare_search(offset))
    }

    fn local_query_guard(&self) -> Option<GuiSearchIssue> {
        match ffinder_query_engine::split_client_query(&self.search_text) {
            ffinder_query_engine::ClientQuerySplit::Ordinary => None,
            ffinder_query_engine::ClientQuerySplit::Incomplete(diag)
            | ffinder_query_engine::ClientQuerySplit::Diagnostic(diag) => {
                Some(GuiSearchIssue::InvalidQuery {
                    message: diag.message,
                })
            }
            ffinder_query_engine::ClientQuerySplit::Local(_) => {
                Some(GuiSearchIssue::InvalidQuery {
                    message: "Local tag: and content: filters are not sent to the indexing service. Use the local Tag or Content tools.".into(),
                })
            }
        }
    }

    fn prepare_search(&mut self, offset: usize) -> SearchRequest {
        self.request_offset = offset;
        let id = self.next_cancellation_id();
        self.active_cancellation_id = Some(id.clone());
        self.is_searching = true;
        self.search_issue = None;
        if offset == 0 {
            self.search_preferred = if self.has_query() && self.sort().is_none() {
                self.recent.preferred()
            } else {
                Vec::new()
            };
        }
        SearchRequest {
            preferred: self.search_preferred.clone(),
            query: self.search_text.clone(),
            page: PageSpec {
                offset,
                limit: if self.search_text.trim().is_empty() {
                    ffinder_ipc::FILE_PAGE_SIZE
                } else if offset == 0 {
                    DEFAULT_PAGE_LIMIT
                } else {
                    CONTINUATION_LIMIT
                },
            },
            cancellation_id: Some(id),
            sort: self
                .sort()
                .or_else(|| {
                    self.has_query()
                        .then_some((GuiSortColumn::Relevance, SortDirection::Ascending))
                })
                .map(|(field, direction)| SortOrder {
                    field,
                    descending: direction == SortDirection::Descending,
                }),
        }
    }

    pub fn run_search<C: GuiIpcClient + ?Sized>(&mut self, client: &mut C) {
        if let Some(request) = self.begin_search(client, 0) {
            self.apply_search_response(client.send(IpcRequest::Search(request)));
        }
    }

    pub fn load_next_page<C: GuiIpcClient + ?Sized>(&mut self, client: &mut C) {
        if let Some(offset) = self.next_offset
            && let Some(request) = self.begin_search(client, offset)
        {
            self.apply_next_page(client.send(IpcRequest::Search(request)));
        }
    }

    fn apply_next_page(&mut self, response: Result<IpcResponse, GuiServiceError>) {
        if !self.is_searching {
            return;
        }
        if let Ok(IpcResponse::Search {
            generation,
            rows,
            next_offset,
            corrected,
        }) = response
        {
            if self.result_generation != Some(generation)
                || self.corrected != corrected
                || self.request_offset != self.search_results.len()
                || next_offset
                    .is_some_and(|next| rows.is_empty() || next != self.request_offset + rows.len())
            {
                self.clear_results();
                self.is_searching = false;
                self.active_cancellation_id = None;
                self.search_issue = Some(GuiSearchIssue::UnexpectedResponse {
                    message: "The index changed. Run the search again to get the latest results."
                        .into(),
                });
                return;
            }
            self.search_results
                .extend(rows.iter().map(row_to_gui_result));
            self.next_offset = next_offset;
            self.search_issue = None;
            self.clamp_selection();
            self.is_searching = false;
            self.active_cancellation_id = None;
        } else {
            self.apply_search_response(response);
        }
    }
    fn apply_search_response(&mut self, response: Result<IpcResponse, GuiServiceError>) {
        if !self.is_searching {
            return;
        }
        match response {
            Ok(IpcResponse::FilePage {
                generation,
                rows,
                total,
                scanning,
                preview,
            }) if self.search_text.trim().is_empty() => {
                self.receive_files(generation, rows, total, scanning, preview);
            }
            Ok(IpcResponse::Search {
                generation,
                rows,
                next_offset,
                corrected,
            }) => {
                self.corrected = corrected;
                let selected = self.selected_result_path().map(str::to_owned);
                self.selected_result = None;
                self.result_generation = Some(generation);
                self.search_results = rows.iter().map(row_to_gui_result).collect();
                self.marked.retain(&self.search_results);
                self.next_offset = next_offset;
                self.search_issue = None;
                // Only an automatic refresh retains the old rows. Follow
                // the selected file across reordering, never its row number.
                self.selected_result = selected
                    .and_then(|path| self.search_results.iter().position(|row| row.path == path));
            }
            Ok(IpcResponse::Cancelled) => {
                self.search_issue = Some(GuiSearchIssue::Cancelled);
            }
            Ok(IpcResponse::Error { code, message }) => {
                self.search_issue = Some(search_issue_from_ipc_error(code, message));
                self.clear_results();
            }
            Ok(_) => {
                self.search_issue = Some(GuiSearchIssue::UnexpectedResponse {
                    message: "service returned an unexpected search response".to_owned(),
                });
                self.clear_results();
            }
            Err(GuiServiceError::TimedOut { cancellation_id }) => {
                self.active_cancellation_id = Some(cancellation_id);
                self.search_issue = Some(GuiSearchIssue::Cancelled);
            }
            Err(error) => {
                if matches!(error, GuiServiceError::ServiceUnavailable { .. }) {
                    self.record_connection_failure();
                }
                self.search_issue = Some(search_issue_from_service_error(error));
                self.clear_results();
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

    fn clear_results(&mut self) {
        self.files = None;
        self.search_results.clear();
        self.selected_result = None;
        self.corrected = None;
        self.marked.clear();
        self.next_offset = None;
        self.search_preferred.clear();
        self.result_generation = None;
        self.last_action_issue = None;
    }

    pub fn set_search_text(&mut self, value: impl Into<String>) {
        let value = value.into();
        if self.search_text != value {
            self.clear_results();
            self.search_issue = None;
            self.search_text = value;
        }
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

    fn has_query(&self) -> bool {
        !self.search_text.trim().is_empty()
    }

    /// Changes the order of what is on screen. The list of all files and
    /// search results each keep their own.
    pub fn set_sort(&mut self, column: GuiSortColumn, direction: SortDirection) {
        self.replace_sort(Some((column, direction)));
    }

    fn replace_sort(&mut self, sort: Option<(GuiSortColumn, SortDirection)>) {
        if self.has_query() {
            self.search_sort = sort;
        } else {
            self.sort = sort;
        }
        // Rows on screen stay until the service returns the new order. They
        // must not be merged with it.
        self.result_generation = None;
        self.next_offset = None;
        self.persist_preferences(Some(if self.has_query() {
            layout_save::SortChange::Search
        } else {
            layout_save::SortChange::Browse
        }));
    }

    /// The order on screen. The full file list uses paths by default.
    fn shown_sort(&self) -> Option<(GuiSortColumn, SortDirection)> {
        self.sort().or_else(|| {
            self.files
                .is_some()
                .then_some((GuiSortColumn::Path, SortDirection::Ascending))
        })
    }

    /// Choosing the current column reverses it. Sizes and dates start with
    /// the largest and newest.
    fn toggle_sort(&mut self, column: GuiSortColumn) {
        let direction = match self.shown_sort() {
            Some((current, SortDirection::Ascending)) if current == column => {
                SortDirection::Descending
            }
            Some((current, SortDirection::Descending)) if current == column => {
                SortDirection::Ascending
            }
            _ if matches!(
                column,
                GuiSortColumn::Size | GuiSortColumn::Modified | GuiSortColumn::Created
            ) =>
            {
                SortDirection::Descending
            }
            _ => SortDirection::Ascending,
        };
        self.set_sort(column, direction);
    }

    pub fn set_panel(&mut self, panel: GuiPanel) {
        self.panel = panel;
        self.persist_gui_preferences();
    }

    #[must_use]
    pub const fn panel(&self) -> GuiPanel {
        self.panel
    }

    /// The order the user chose for what is on screen.
    #[must_use]
    pub fn sort(&self) -> Option<(GuiSortColumn, SortDirection)> {
        if self.has_query() {
            self.search_sort
        } else {
            self.sort
        }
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

    /// The last visible column stays, because a table needs one.
    pub fn set_result_column_visible(&mut self, column: GuiResultColumn, visible: bool) {
        let mut others = self.result_columns.iter();
        if !visible && !others.any(|other| other.is_visible() && other.column() != column) {
            return;
        }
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
        self.flush_layout();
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
        self.flush_layout();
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
        if candidates::query_has_local_clause(&query) {
            self.profile_issue = Some(GuiProfileIssue {
                message:
                    "Searches containing content: or tag: cannot be saved in the ordinary profile."
                        .to_owned(),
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

    fn profile_for_write(&mut self) -> Option<layout_save::ProfileUpdate> {
        self.profile_issue = None;
        // A bookmark or history edit must see the latest layout, including
        // changes made while an earlier save was still in progress.
        self.finish_layout_write();
        match layout_save::read_for_update(&self.profile_path) {
            Ok(mut profile) => {
                if self.layout_save.changed.is_some() {
                    let merged = layout_save::merge_preferences(
                        profile.gui_preferences(),
                        &self.layout_save.baseline,
                        &self.gui_preferences(),
                        None,
                    );
                    profile.set_gui_preferences(merged);
                }
                Some(profile)
            }
            Err(issue) => {
                self.profile_issue = Some(issue);
                None
            }
        }
    }

    fn write_and_apply_profile(&mut self, profile: &layout_save::ProfileUpdate) {
        self.profile_issue = None;
        match write_gui_profile(&self.profile_path, profile) {
            Ok(()) => {
                self.layout_save.changed = None;
                // Saved defaults may belong to a different tab or window.
                // Keep the order used to request the preceding page.
                let active = (self.panel, self.sort, self.search_sort);
                self.apply_profile(profile);
                (self.panel, self.sort, self.search_sort) = active;
            }
            Err(issue) => self.profile_issue = Some(issue),
        }
    }

    fn apply_profile(&mut self, profile: &UserProfile) {
        self.recent = recent::Recent::from_profile(profile);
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
        self.search_sort = preferences.search_sort().map(gui_sort_from_preference);
        self.shortcut = shortcut::from_preference(preferences.shortcut());
        self.space_map = preferences.space_map();
        self.result_columns = preferences.result_columns().to_vec();
        self.metadata_warning_accepted = preferences.is_metadata_warning_accepted();
        self.layout_save.baseline = self.gui_preferences();
    }

    fn persist_gui_preferences(&mut self) {
        self.persist_preferences(None);
    }

    fn persist_preferences(&mut self, sort_changed: Option<layout_save::SortChange>) {
        if self.profile_path.trim().is_empty() {
            return;
        }
        let Some(mut profile) = self.profile_for_write() else {
            return;
        };
        let merged = layout_save::merge_preferences(
            profile.gui_preferences(),
            &self.layout_save.baseline,
            &self.gui_preferences(),
            sort_changed,
        );
        profile.set_gui_preferences(merged);
        self.write_and_apply_profile(&profile);
    }

    fn gui_preferences(&self) -> GuiPreferences {
        GuiPreferences::new(
            gui_panel_to_preference(self.panel),
            self.window_geometry,
            self.sort.and_then(gui_sort_to_preference),
            self.result_columns.clone(),
            self.metadata_warning_accepted,
        )
        .with_search_sort(self.search_sort.and_then(gui_sort_to_preference))
        .with_shortcut(shortcut::to_preference(self.shortcut))
        .with_space_map(self.space_map)
    }

    fn next_cancellation_id(&mut self) -> String {
        let id = format!(
            "gui-search-{}-{}",
            std::process::id(),
            self.next_search_number
        );
        self.next_search_number += 1;
        id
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

fn write_gui_profile(
    path: &str,
    profile: &layout_save::ProfileUpdate,
) -> Result<(), GuiProfileIssue> {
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
        GuiPanel::Search | GuiPanel::Space => GuiPanelPreference::Search,
        GuiPanel::Settings => GuiPanelPreference::Settings,
        GuiPanel::Diagnostics => GuiPanelPreference::Diagnostics,
    }
}

fn gui_sort_from_preference(preference: GuiSortPreference) -> (GuiSortColumn, SortDirection) {
    (
        match preference.column() {
            GuiSortColumnPreference::Name => GuiSortColumn::Name,
            GuiSortColumnPreference::Path => GuiSortColumn::Path,
            GuiSortColumnPreference::Size => GuiSortColumn::Size,
            GuiSortColumnPreference::Modified => GuiSortColumn::Modified,
            GuiSortColumnPreference::Created => GuiSortColumn::Created,
            GuiSortColumnPreference::Kind => GuiSortColumn::Kind,
        },
        match preference.direction() {
            SortDirectionPreference::Ascending => SortDirection::Ascending,
            SortDirectionPreference::Descending => SortDirection::Descending,
        },
    )
}

fn gui_sort_to_preference(
    (column, direction): (GuiSortColumn, SortDirection),
) -> Option<GuiSortPreference> {
    Some(GuiSortPreference::new(
        match column {
            GuiSortColumn::Name => GuiSortColumnPreference::Name,
            GuiSortColumn::Path => GuiSortColumnPreference::Path,
            GuiSortColumn::Size => GuiSortColumnPreference::Size,
            GuiSortColumn::Modified => GuiSortColumnPreference::Modified,
            GuiSortColumn::Created => GuiSortColumnPreference::Created,
            GuiSortColumn::Kind => GuiSortColumnPreference::Kind,
            // The best match is the order without a choice. No column shows
            // the source.
            GuiSortColumn::Relevance | GuiSortColumn::Source => return None,
        },
        match direction {
            SortDirection::Ascending => SortDirectionPreference::Ascending,
            SortDirection::Descending => SortDirectionPreference::Descending,
        },
    ))
}

fn sort_column(column: GuiResultColumn) -> GuiSortColumn {
    match column {
        GuiResultColumn::Name => GuiSortColumn::Name,
        GuiResultColumn::Path => GuiSortColumn::Path,
        GuiResultColumn::Size => GuiSortColumn::Size,
        GuiResultColumn::Modified => GuiSortColumn::Modified,
        GuiResultColumn::Created => GuiSortColumn::Created,
        GuiResultColumn::Kind => GuiSortColumn::Kind,
    }
}

/// Decimal units: 1 KB is 1000 bytes.
fn size_text(bytes: u64) -> String {
    if bytes < 1000 {
        return format!("{bytes} B");
    }
    let mut size = bytes as f64;
    let mut unit = "";
    for next in ["KB", "MB", "GB", "TB"] {
        // 999.95 would be shown as 1000.0.
        if size < 999.95 {
            break;
        }
        size /= 1000.0;
        unit = next;
    }
    format!("{size:.1} {unit}")
}

fn gui_result_column_label(column: GuiResultColumn) -> &'static str {
    match column {
        GuiResultColumn::Name => "Name",
        GuiResultColumn::Path => "Folder",
        GuiResultColumn::Size => "Size",
        GuiResultColumn::Modified => "Modified",
        GuiResultColumn::Created => "Created",
        GuiResultColumn::Kind => "Type",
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
    use ffinder_core_model::ItemKind;
    let (size_text, modified_text, created_text, kind_text) = if let Some(metadata) = row.metadata()
    {
        let size = if metadata.kind == ItemKind::Other {
            "—".to_owned()
        } else {
            size_text(metadata.size_bytes)
        };
        let modified = time_text(metadata.times.modified);
        let created = time_text(metadata.times.created);
        let name = display_name_from_path(row.path());
        let kind = ffinder_query_engine::file_type(&name, metadata.kind);
        (size, modified, created, kind)
    } else {
        (
            "unknown".to_owned(),
            "unknown".to_owned(),
            "unknown".to_owned(),
            "unknown".to_owned(),
        )
    };
    GuiSearchResult {
        name: display_name_from_path(row.path()),
        path: row.path().to_owned(),
        size_text,
        modified_text,
        created_text,
        kind_text,
    }
}

/// Local date and time, or a dash if the time is not known.
fn time_text(seconds: u32) -> String {
    match chrono::DateTime::from_timestamp(seconds.into(), 0) {
        Some(time) if seconds > 0 => time
            .with_timezone(&chrono::Local)
            .format("%Y-%m-%d %H:%M")
            .to_string(),
        _ => "—".to_owned(),
    }
}

/// The index stores forward slashes. Windows and its programs expect these.
fn windows_path(path: &str) -> String {
    path.replace('/', "\\")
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

const MIN_COLUMN_WIDTH: u32 = 70;
const MIN_PATH_WIDTH: u32 = 160;

/// Column widths on screen. The path fills the space that is left when the
/// window or the set of columns changes. Dragged widths stay until then.
#[derive(Default)]
struct ResultLayout {
    columns: Vec<GuiResultColumnPreference>,
    browsing: bool,
    available: f32,
    widths: Vec<f32>,
    /// The table must drop the widths it stored itself.
    changed: bool,
}

impl ResultLayout {
    fn fit(&mut self, columns: &[GuiResultColumnPreference], browsing: bool, available: f32) {
        let new_columns = self.columns != columns;
        if new_columns {
            self.columns = columns.to_vec();
            self.widths = columns
                .iter()
                .map(|column| column.width().max(MIN_COLUMN_WIDTH) as f32)
                .collect();
        }
        if new_columns || (self.available - available).abs() > 0.5 {
            self.available = available;
            let flexible = columns
                .iter()
                .position(|column| column.column() == GuiResultColumn::Path)
                .unwrap_or_default();
            let others: f32 = self.widths.iter().sum::<f32>() - self.widths[flexible];
            self.widths[flexible] = (available - others).max(MIN_PATH_WIDTH as f32);
            self.changed = true;
        }
        // Browsing and searching use separate tables with the same widths.
        self.changed |= std::mem::replace(&mut self.browsing, browsing) != browsing;
    }
}

fn accessible(response: egui::Response, label: &str) -> egui::Response {
    response
        .ctx
        .accesskit_node_builder(response.id, |node| node.set_label(label));
    response
}

type ServiceReply = Result<IpcResponse, GuiServiceError>;
use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
};

const QUEUED: u8 = 0;
const DISPATCHED: u8 = 1;
const CANCELLED: u8 = 2;
const FINISHED: u8 = 3;

struct Job {
    request: IpcRequest,
    stage: Option<Arc<AtomicU8>>,
}

impl Job {
    fn run(&self, client: &mut impl GuiIpcClient) -> ServiceReply {
        if matches!(self.request, IpcRequest::Cancel(_)) {
            // A cancellation can reach the server just ahead of Search.
            // Retry only while that same worker is awaiting its response.
            loop {
                if self.finished() {
                    return Ok(IpcResponse::Cancelled);
                }
                let result = client.send(self.request.clone());
                if !matches!(
                    result,
                    Ok(IpcResponse::Error {
                        code: IpcErrorCode::CancellationNotFound,
                        ..
                    })
                ) {
                    return result;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        }
        if self
            .stage
            .as_ref()
            .is_some_and(|s| s.load(Ordering::Acquire) == CANCELLED)
        {
            return Ok(IpcResponse::Cancelled);
        }
        match negotiate(client) {
            Ok(()) => {}
            Err(IpcResponseOrServiceError::Service(error)) => return Err(error),
            Err(IpcResponseOrServiceError::Response(response)) => return Ok(response),
        }
        if let Some(stage) = &self.stage
            && stage
                .compare_exchange(QUEUED, DISPATCHED, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
        {
            return Ok(IpcResponse::Cancelled);
        }
        client.send(self.request.clone())
    }
    fn finished(&self) -> bool {
        self.stage
            .as_ref()
            .is_some_and(|s| s.load(Ordering::Acquire) == FINISHED)
    }
}

/// Each lane accepts one waiting operation. A slow rebuild cannot block
/// search or Stop. Only the UI thread applies responses to visible state.
struct BackgroundClient {
    requests: std::sync::mpsc::SyncSender<Job>,
    replies: std::sync::mpsc::Receiver<(IpcRequest, ServiceReply)>,
}

impl BackgroundClient {
    fn new(mut client: impl GuiIpcClient + Send + 'static) -> Self {
        let (requests, rx) = std::sync::mpsc::sync_channel::<Job>(1);
        let (tx, replies) = std::sync::mpsc::sync_channel(1);
        std::thread::spawn(move || {
            while let Ok(job) = rx.recv() {
                let result = job.run(&mut client);
                if let Some(stage) = &job.stage
                    && matches!(job.request, IpcRequest::Search(_))
                {
                    stage.store(FINISHED, Ordering::Release);
                }
                if tx.send((job.request, result)).is_err() {
                    break;
                }
            }
        });
        Self { requests, replies }
    }
    fn submit(&self, request: IpcRequest) -> bool {
        self.requests
            .try_send(Job {
                request,
                stage: None,
            })
            .is_ok()
    }
}

type ClientFactory = std::sync::Arc<dyn Fn() -> Box<dyn GuiIpcClient + Send> + Send + Sync>;

pub struct FFinderGuiApp {
    palette: Option<tools::Palette>,
    shelf: shelf::Shelf,
    changes: rename::Changes,
    locks: Option<locks::LockDialog>,
    lock_in_flight: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    client_factory: ClientFactory,
    state: FFinderGuiState,
    control: BackgroundClient,
    search: BackgroundClient,
    cancel: BackgroundClient,
    /// Reads folders for the disk space page.
    details: BackgroundClient,
    details_pending: bool,
    space: space::Space,
    capacity: space::Capacity,
    trends: Option<trends::Trends>,
    /// Other places that the disk space page has read, the last one at the end.
    kept_spaces: Vec<space::Space>,
    duplicates: Option<duplicates::Duplicates>,
    preview: Option<preview::Preview>,
    preview_load: Option<preview::Load>,
    control_pending: bool,
    pending_cancels: usize,
    search_stage: Option<Arc<AtomicU8>>,
    // The UI owns the newest pending edit. Never queue obsolete text behind
    // a search that is still negotiating or draining a cancellation.
    pending_search: Option<(f64, usize)>,
    /// The order changed. Search again as soon as the worker is free.
    resort: bool,
    /// Rows of the last query, shown until the next ones arrive.
    previous_rows: Vec<GuiSearchResult>,
    /// Enter was pressed before the results arrived.
    select_first: bool,
    /// The window was opened again. Typing replaces the old query.
    select_query: bool,
    shortcut_support: shortcut::Support,
    recording_shortcut: bool,
    observed_generation: Option<SnapshotGeneration>,
    last_file_request: f64,
    hud_hidden: bool,
    retry_cancel: Option<Job>,
    deferred_refresh: bool,
    cache_directory: Option<String>,
    cache_enabled: Option<bool>,
    cache_notice: Option<String>,
    index_controls: index_controls::IndexControls,
    setup: Option<setup::Setup>,
    reindex: Option<reindex::Reindex>,
    reindex_notice: Option<String>,
    checked_setup: bool,
    folder_root_id: String,
    folder_root_path: String,
    profile_filter_name: String,
    profile_bookmark_name: String,
    profile_bookmark_path: String,
    last_refresh_attempt: Option<std::time::Instant>,
    observed_window_geometry: Option<WindowGeometry>,
    result_layout: ResultLayout,
    scroll_to_selection: bool,
    updates: updates::Updates,
    startup: Option<startup::WindowsSetting<StartupMode>>,
    explorer: Option<startup::WindowsSetting<bool>>,
    activity: activity::ActivityView,
    navigation: navigation::Navigation,
    file_actions: Option<Arc<dyn FileActions>>,
    recycle: Option<actions::Recycle>,
    tags: tags::TagState,
    content: content::ContentState,
    compare: compare::CompareState,
    cleanup: cleanup::CleanupState,
    similar: similar::SimilarState,
    archives: archives::ArchiveState,
    conversion: conversion::ConversionState,
    launcher: launcher::LauncherState,
}

impl FFinderGuiApp {
    #[must_use]
    pub fn new(client: impl GuiIpcClient + Clone + Send + 'static) -> Self {
        Self::new_with_periodic_trends(client, true)
    }

    fn new_with_periodic_trends(
        client: impl GuiIpcClient + Clone + Send + 'static,
        periodic: bool,
    ) -> Self {
        let mut state = FFinderGuiState::new();
        state.load_default_profile_if_available();
        let trends =
            trends::trusted_path().map(|path| trends::Trends::new(client.clone(), path, periodic));
        let mut app = Self::with_state(client, state);
        app.trends = trends;
        app.updates = updates::Updates::load();
        app
    }

    fn with_state(
        client: impl GuiIpcClient + Clone + Send + 'static,
        state: FFinderGuiState,
    ) -> Self {
        let observed_window_geometry = state.window_geometry();
        let template = std::sync::Mutex::new(client.clone());
        let client_factory: ClientFactory = std::sync::Arc::new(move || {
            let cloned = template.lock().expect("client template mutex").clone();
            Box::new(cloned)
        });
        Self {
            palette: None,
            shelf: shelf::Shelf::default(),
            changes: rename::Changes::default(),
            locks: None,
            lock_in_flight: std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            client_factory,
            state,
            control: BackgroundClient::new(client.clone()),
            search: BackgroundClient::new(client.clone()),
            cancel: BackgroundClient::new(client.clone()),
            details: BackgroundClient::new(client),
            details_pending: false,
            space: space::Space::default(),
            capacity: space::Capacity::default(),
            trends: None,
            kept_spaces: Vec::new(),
            duplicates: None,
            preview: None,
            preview_load: None,
            control_pending: false,
            pending_cancels: 0,
            search_stage: None,
            pending_search: None,
            resort: false,
            previous_rows: Vec::new(),
            select_first: false,
            select_query: false,
            shortcut_support: shortcut::Support::None,
            recording_shortcut: false,
            observed_generation: None,
            last_file_request: 0.0,
            hud_hidden: false,
            retry_cancel: None,
            deferred_refresh: false,
            cache_directory: None,
            cache_enabled: None,
            cache_notice: None,
            index_controls: index_controls::IndexControls::default(),
            setup: None,
            reindex: None,
            reindex_notice: None,
            checked_setup: false,
            folder_root_id: String::new(),
            folder_root_path: String::new(),
            profile_filter_name: String::new(),
            profile_bookmark_name: String::new(),
            profile_bookmark_path: String::new(),
            last_refresh_attempt: None,
            observed_window_geometry,
            result_layout: ResultLayout::default(),
            scroll_to_selection: false,
            updates: updates::Updates::disabled(),
            startup: None,
            explorer: None,
            activity: activity::ActivityView::default(),
            navigation: navigation::Navigation::default(),
            file_actions: None,
            recycle: None,
            tags: tags::TagState::default(),
            content: content::ContentState::default(),
            compare: compare::CompareState::default(),
            cleanup: cleanup::CleanupState::default(),
            similar: similar::SimilarState::default(),
            archives: archives::ArchiveState::default(),
            conversion: conversion::ConversionState::default(),
            launcher: launcher::LauncherState::default(),
        }
    }

    pub fn set_startup_handler(&mut self, handler: Option<StartupHandler>) {
        self.startup = handler.map(startup::WindowsSetting::new);
    }

    pub fn set_explorer_handler(&mut self, handler: Option<ExplorerHandler>) {
        self.explorer = handler.map(startup::WindowsSetting::new);
    }

    pub fn search_in_folder(&mut self, query: String) {
        self.state.on_hud_shown();
        self.state.set_search_text(query);
        self.select_query = false;
        self.pending_search = Some((0.0, 0));
    }

    /// The window where the user left it, or in a comfortable size.
    #[must_use]
    pub fn viewport(&self) -> egui::ViewportBuilder {
        let viewport = egui::ViewportBuilder::default()
            .with_title("FFinder")
            .with_icon(app_icon())
            .with_min_inner_size([480.0, 360.0]);
        match self.state.window_geometry() {
            Some(geometry) => viewport
                .with_position([geometry.x() as f32, geometry.y() as f32])
                .with_inner_size([geometry.width() as f32, geometry.height() as f32]),
            None => viewport.with_inner_size([1100.0, 720.0]),
        }
    }

    /// The tray made the HUD visible again.
    pub const fn on_hud_shown(&mut self) {
        self.hud_hidden = false;
        self.select_query = true;
        self.recording_shortcut = false;
        // A quiet tray launch may have received the initial root list while hidden.
        if self.setup.is_some() && matches!(self.state.panel, GuiPanel::Settings) {
            return;
        }
        self.state.on_hud_shown();
    }

    /// Open a live diagnostics view without changing the saved startup panel.
    pub fn show_diagnostics(&mut self) {
        self.state.panel = GuiPanel::Diagnostics;
        self.refresh_status();
    }

    /// The tray hid the HUD; state is retained for the next reopen.
    pub const fn on_hud_hidden(&mut self) {
        self.hud_hidden = true;
        self.recording_shortcut = false;
        self.state.on_hud_hidden();
    }

    #[must_use]
    pub const fn is_hud_hidden(&self) -> bool {
        self.hud_hidden
    }

    pub fn refresh_status(&mut self) {
        if self.control_pending {
            self.deferred_refresh = true;
            return;
        }
        self.last_refresh_attempt = Some(std::time::Instant::now());
        self.submit_control(IpcRequest::Status);
    }

    fn submit_control(&mut self, request: IpcRequest) {
        if self.control_pending {
            return;
        }
        self.state.folder_root_issue = None;
        self.control_pending = self.control.submit(request);
        if !self.control_pending {
            if self.reindex.take().is_some() {
                self.reindex_notice = Some("Reindex interrupted. Reconnect and try again.".into());
            }
            self.state.record_connection_failure();
            self.state.service_issue = Some(GuiServiceIssue::Transport {
                message: "Service worker unavailable. Reopen FFinder.".into(),
            });
        }
    }

    fn cancel_active_search(&mut self) {
        self.pending_search = None;
        self.cancel_tag_search();
        if let Some(cancellation_id) = self.state.active_cancellation_id.take() {
            if let Some(stage) = self.search_stage.as_ref().cloned()
                && stage.swap(CANCELLED, Ordering::AcqRel) == DISPATCHED
            {
                // There is only one search worker. When another request has
                // reached dispatch, any previously deferred cancel is obsolete.
                self.retry_cancel = Some(Job {
                    request: IpcRequest::Cancel(CancelRequest { cancellation_id }),
                    stage: Some(stage),
                });
                self.send_pending_cancel();
            }
            self.state.is_searching = false;
            self.state.search_issue = Some(GuiSearchIssue::Cancelled);
        }
    }

    fn send_pending_cancel(&mut self) {
        if let Some(job) = self.retry_cancel.take()
            && !job.finished()
        {
            match self.cancel.requests.try_send(job) {
                Ok(()) => self.pending_cancels += 1,
                Err(std::sync::mpsc::TrySendError::Full(job)) => self.retry_cancel = Some(job),
                Err(std::sync::mpsc::TrySendError::Disconnected(_)) => {
                    self.state.search_issue = Some(GuiSearchIssue::Transport {
                        message: "Cancellation worker unavailable.".into(),
                    })
                }
            }
        }
    }

    fn receive_background(&mut self) {
        while let Ok((_, reply)) = self.cancel.replies.try_recv() {
            self.pending_cancels = self.pending_cancels.saturating_sub(1);
            if !matches!(reply, Ok(IpcResponse::Cancelled))
                && matches!(self.state.search_issue, Some(GuiSearchIssue::Cancelled))
            {
                self.state.search_issue = Some(GuiSearchIssue::Transport {
                    message: "Search dismissed. The service did not confirm cancellation.".into(),
                });
            }
        }
        self.send_pending_cancel();
        while let Ok((request, response)) = self.control.replies.try_recv() {
            self.control_pending = false;
            if self.reindex.is_some() {
                self.receive_reindex(request, response);
                continue;
            }
            match request {
                IpcRequest::Status => {
                    let success = matches!(response, Ok(IpcResponse::Status(_)));
                    self.state.receive_status(response);
                    if success && self.state.actions_enabled() {
                        self.submit_control(IpcRequest::Indexing(
                            ffinder_ipc::IndexingAction::Status,
                        ));
                    }
                }
                IpcRequest::Indexing(action) => self.receive_indexing(action, response),
                IpcRequest::FolderExclusions { id, exclusions } => {
                    if exclusions.is_some() {
                        self.activity = activity::ActivityView::default();
                    }
                    self.receive_exclusions(&id, exclusions.is_some(), response);
                }
                IpcRequest::FolderSetup { .. } => match response {
                    Ok(IpcResponse::FolderRoots { roots }) => {
                        self.state
                            .receive_roots(Ok(IpcResponse::FolderRoots { roots }));
                        self.setup = None;
                        self.state.on_hud_shown();
                    }
                    reply => {
                        if let Some(setup) = self.setup.as_mut() {
                            let message = match reply {
                                Ok(IpcResponse::Error { message, .. }) => message,
                                _ => "Could not confirm setup. Refresh and check the service version before retrying.".into(),
                            };
                            setup.error = Some(message);
                        }
                    }
                },
                IpcRequest::FolderRoots => {
                    if !self.checked_setup
                        && let Ok(IpcResponse::FolderRoots { roots }) = &response
                    {
                        self.checked_setup = true;
                        if roots.is_empty()
                            && self.state.panel == GuiPanel::Search
                            && self.state.search_text.is_empty()
                        {
                            self.setup = Some(setup::Setup::new(true));
                            self.state.panel = GuiPanel::Settings;
                        }
                    }
                    self.state.receive_roots(response);
                    if self.state.panel == GuiPanel::Settings && self.state.actions_enabled() {
                        self.submit_control(IpcRequest::Cache(CacheAction::Status));
                    }
                }
                IpcRequest::ChangeHistory(action) => self.activity.receive(action, response),
                IpcRequest::Cache(action) => match response {
                    Ok(IpcResponse::CacheStatus { enabled, directory }) => {
                        self.cache_directory = Some(directory);
                        self.cache_enabled = Some(enabled);
                        let message = match action {
                            CacheAction::Enable => {
                                "Caching enabled. New indexes will be saved after scanning."
                            }
                            CacheAction::Disable => "Caching disabled and saved indexes cleared.",
                            CacheAction::Clear => {
                                "Cache cleared. The next complete scan can save it again."
                            }
                            CacheAction::Status => "",
                        };
                        self.cache_notice = (!message.is_empty()).then(|| message.to_owned());
                    }
                    Ok(IpcResponse::Error { message, .. }) => self.cache_notice = Some(message),
                    _ => {
                        self.cache_enabled = None;
                        self.cache_notice =
                            Some("Cache status unavailable. Refresh to try again.".into());
                    }
                },
                other => {
                    let adding = matches!(other, IpcRequest::FolderRootAdd { .. });
                    if matches!(other, IpcRequest::FolderRootRemove { .. }) {
                        self.activity = activity::ActivityView::default();
                    }
                    self.state.receive_folder_action(other, response);
                    if adding && self.state.folder_root_issue().is_none() {
                        self.folder_root_id.clear();
                        self.folder_root_path.clear();
                    }
                }
            }
        }
        if self.deferred_refresh && !self.control_pending {
            self.deferred_refresh = false;
            self.refresh_status();
        }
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

    fn refresh_live_results(&mut self, ctx: &egui::Context) {
        if self.hud_hidden
            || self.state.panel != GuiPanel::Search
            || self.pending_search.is_some()
            || self.search_stage.is_some()
            || !self.state.actions_enabled()
        {
            return;
        }
        match self.state.search_issue {
            Some(GuiSearchIssue::ServiceUnavailable { .. }) => {
                self.submit_search(0);
                ctx.request_repaint();
                return;
            }
            Some(_) => return,
            None => {}
        }
        if self.state.search_text.trim().is_empty() {
            self.refresh_files(ctx);
            return;
        }
        let Some(displayed) = self.state.result_generation else {
            return;
        };
        // The standalone window has no tray probe. Poll only while a
        // completed query is visible, and do not interrupt a folder action.
        const INTERVAL: std::time::Duration = std::time::Duration::from_secs(3);
        if !self.control_pending
            && let Some(last) = self.last_refresh_attempt
        {
            let remaining = INTERVAL.saturating_sub(last.elapsed());
            if remaining.is_zero() {
                self.refresh_status();
                ctx.request_repaint();
            } else {
                ctx.request_repaint_after(remaining);
            }
        }
        let Some(current) = self
            .state
            .status
            .as_ref()
            .and_then(|status| status.generation)
        else {
            return;
        };
        let previous = self.observed_generation.replace(current);
        if current != displayed
            && previous != Some(current)
            && (previous.is_some() || current > displayed)
        {
            if candidates::query_has_local_clause(&self.state.search_text) {
                return;
            }
            self.dispatch_search(0);
            ctx.request_repaint();
        }
    }
}

/// NTFS compares names one UTF-16 unit at a time, so ß never equals SS.
#[must_use]
pub fn fold_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            let mut upper = c.to_uppercase();
            match (upper.next(), upper.next()) {
                (Some(one), None) => one,
                _ => c,
            }
        })
        .collect()
}

impl eframe::App for FFinderGuiApp {
    fn on_exit(&mut self) {
        self.save_window_geometry();
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.guard_close(ctx);
        self.observe_window_geometry(ctx);
        self.render_frame(ctx);
    }
}

impl FFinderGuiApp {
    fn guard_close(&mut self, ctx: &egui::Context) {
        if self.file_operation_active() && ctx.input(|input| input.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.report_exit_blocked();
        }
    }

    /// A confirmed mutation owns the window until it reports an outcome.
    pub fn file_operation_active(&self) -> bool {
        self.changes.busy()
            || matches!(self.recycle, Some(actions::Recycle::Working(..)))
            || self.conversion.is_busy()
    }

    pub fn report_exit_blocked(&mut self) {
        self.state.last_action_issue = Some(
            "A file operation is running. Wait for it to finish or select Stop safely.".into(),
        );
    }

    fn render_frame(&mut self, ctx: &egui::Context) {
        self.receive_background();
        while let Ok((IpcRequest::Search(request), result)) = self.search.replies.try_recv() {
            if self.state.active_cancellation_id != request.cancellation_id {
                if self.state.active_cancellation_id.is_none() {
                    self.search_stage = None;
                }
                continue;
            }
            self.search_stage = None;
            if self.state.search_text != request.query {
                self.state.is_searching = false;
                self.state.active_cancellation_id = None;
                self.state.next_offset = None;
            } else if request.page.offset == 0 {
                // A new list or a new order starts from the top.
                if self.state.result_generation.is_none() {
                    self.scroll_to_selection = true;
                }
                self.state.apply_search_response(result);
                if std::mem::take(&mut self.select_first) {
                    self.select_first_result();
                }
            } else if let Ok(IpcResponse::Search {
                generation,
                corrected,
                ..
            }) = &result
                && (self.state.result_generation != Some(*generation)
                    || self.state.corrected != *corrected)
            {
                // A concurrent publication can reorder everything. Disarm
                // the old list and restart with the new first page.
                self.state.active_cancellation_id = None;
                self.submit_search(0);
            } else {
                self.state.apply_next_page(result);
            }
        }
        self.drive_auto_retry();
        self.drive_updates(ctx);
        if self.control_pending || self.search_stage.is_some() || self.pending_cancels > 0 {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
        self.close_preview_with_keys(ctx);
        self.tool_keys(ctx);
        match self.state.panel {
            GuiPanel::Search => self.render_search_screen(ctx),
            GuiPanel::Space if self.duplicates.is_some() => self.render_duplicates(ctx),
            GuiPanel::Space => self.render_space(ctx),
            panel => self.render_page(ctx, panel),
        }
        self.drive_palette(ctx);
        self.drive_shelf(ctx);
        self.drive_changes(ctx);
        self.drive_locks(ctx);
        self.drive_tags(ctx);
        self.drive_content(ctx);
        self.drive_compare(ctx);
        self.drive_cleanup(ctx);
        self.drive_similar(ctx);
        self.drive_archives(ctx);
        self.drive_conversion(ctx);
        self.drive_launcher(ctx);
        self.drive_preview(ctx);
        self.drive_recycle(ctx);
        self.drive_space(ctx);
        if !self.launcher.is_open() {
            self.state.drive_layout_save(ctx);
        }
        if self.resort && self.search_stage.is_none() {
            self.resort = false;
            self.pending_search = None;
            self.dispatch_search(0);
            ctx.request_repaint();
        }
        self.refresh_live_results(ctx);
        if let Some((due, offset)) = self.pending_search {
            let remaining = due - ctx.input(|i| i.time);
            if remaining > 0.0 {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(remaining));
            } else if self.search_stage.is_none() {
                self.submit_search(offset);
                ctx.request_repaint();
            }
        }
        if !self.state.actions_enabled() {
            // Keep frames coming while disconnected so the auto-retry
            // schedule fires without user interaction.
            ctx.request_repaint_after(std::time::Duration::from_millis(1000));
        }
    }
}

impl FFinderGuiApp {
    fn observe_window_geometry(&mut self, ctx: &egui::Context) {
        if self.launcher.is_open() {
            return;
        }
        // Restore the outer position but only the client area size. Zoom changes
        // egui points without resizing the native window.
        let zoom = ctx.zoom_factor();
        let geometry = ctx.input(|input| {
            let viewport = input.viewport();
            let origin = viewport.outer_rect?.min * zoom;
            let size = viewport.inner_rect?.size() * zoom;
            window_geometry_from_egui_rect(egui::Rect::from_min_size(origin, size))
        });
        let Some(geometry) = geometry else {
            return;
        };
        match self.observed_window_geometry {
            None => self.observed_window_geometry = Some(geometry),
            Some(previous) if previous != geometry => {
                self.observed_window_geometry = Some(geometry);
                self.state.window_geometry = Some(geometry);
                self.state.layout_save.schedule();
            }
            Some(_) => {}
        }
    }

    /// Flushes the latest window position and column widths before exiting.
    /// Suppressed while the compact launcher surface is open so ordinary
    /// window geometry is never overwritten.
    pub fn save_window_geometry(&mut self) {
        if self.launcher.is_open() {
            return;
        }
        self.state.flush_layout();
    }

    fn submit_search(&mut self, offset: usize) {
        self.submit_search_mode(offset, false);
    }

    fn submit_search_explicit(&mut self, offset: usize) {
        self.submit_search_mode(offset, true);
    }

    fn submit_search_mode(&mut self, offset: usize, from_enter: bool) {
        self.cancel_active_search();
        match ffinder_query_engine::split_client_query(&self.state.search_text) {
            ffinder_query_engine::ClientQuerySplit::Ordinary => {}
            ffinder_query_engine::ClientQuerySplit::Incomplete(diag)
            | ffinder_query_engine::ClientQuerySplit::Diagnostic(diag) => {
                self.pending_search = None;
                self.state.clear_results();
                self.state.search_issue = Some(GuiSearchIssue::InvalidQuery {
                    message: diag.message,
                });
                return;
            }
            ffinder_query_engine::ClientQuerySplit::Local(local) => {
                if local.content.is_none() && !local.tags.is_empty() {
                    self.pending_search = None;
                    if offset == 0 {
                        self.state.clear_results();
                    }
                    self.start_tag_search(local);
                    return;
                }
                self.pending_search = None;
                self.state.clear_results();
                if let Some(content_clause) = local.content.clone() {
                    if !from_enter {
                        // Never steal focus or fire unsolicited metadata IPC while typing.
                        self.state.search_issue = Some(GuiSearchIssue::InvalidQuery {
                            message: "Press Enter to review scope and scan file contents.".into(),
                        });
                        return;
                    }
                    if !local.tags.is_empty() || !local.metadata_query.trim().is_empty() {
                        self.open_content_search_for_local_query(local);
                    } else {
                        let paths = self.active_scope().unwrap_or_default();
                        if paths.is_empty() {
                            self.state.search_issue = Some(GuiSearchIssue::InvalidQuery {
                                message: "Select files or open Tools -> Search file contents… to review scope before scanning."
                                    .into(),
                            });
                        } else {
                            self.open_content_search(paths, content_clause.value);
                        }
                    }
                }
                return;
            }
        }
        if self.state.search_text.trim().is_empty()
            && self.state.folder_roots.is_empty()
            && self.state.volumes.is_empty()
        {
            self.state.clear_results();
            return;
        }
        if self.search_stage.is_some() {
            self.pending_search = Some((0.0, offset));
            self.state.search_issue = None;
            return;
        }
        if offset == 0 {
            self.state.clear_results();
        }
        self.observed_generation = self
            .state
            .status
            .as_ref()
            .and_then(|status| status.generation);
        self.dispatch_search(offset);
    }

    fn dispatch_search(&mut self, offset: usize) {
        if let Some(issue) = self.state.local_query_guard() {
            self.pending_search = None;
            self.state.search_issue = Some(issue);
            return;
        }
        let request = self.state.prepare_search(offset);
        let stage = Arc::new(AtomicU8::new(QUEUED));
        self.search_stage = Some(Arc::clone(&stage));
        if self
            .search
            .requests
            .try_send(Job {
                request: IpcRequest::Search(request),
                stage: Some(stage),
            })
            .is_err()
        {
            self.search_stage = None;
            self.state
                .apply_search_response(Err(GuiServiceError::transport(
                    "Search worker busy or unavailable. Retry shortly.",
                )));
        }
    }
    /// Enter moves from the search box to the best match. A second Enter
    /// opens it, so that nothing opens by accident.
    fn select_first_result(&mut self) {
        if self.state.has_query()
            && self.state.selected_result().is_none()
            && !self.state.search_results.is_empty()
        {
            self.state.select_result(0);
            self.scroll_to_selection = true;
        }
    }

    /// Keyboard-first result actions. Arrow keys always move the highlight;
    /// the activating keys are ignored while the search box has focus so
    /// Enter there still runs the search.
    fn handle_result_keyboard(&mut self, ui: &egui::Ui, search_box_focused: bool) {
        if self.recycle.is_some() || self.tools_open() {
            return;
        }
        let (down, up, enter, delete, copy, modifiers) = ui.input(|input| {
            (
                input.key_pressed(egui::Key::ArrowDown),
                input.key_pressed(egui::Key::ArrowUp),
                input.key_pressed(egui::Key::Enter),
                input.key_pressed(egui::Key::Delete),
                (input.key_pressed(egui::Key::C) && input.modifiers.command)
                    || input.events.contains(&egui::Event::Copy),
                input.modifiers,
            )
        });
        if down || up {
            self.scroll_to_selection = true;
            let last = self.state.search_results.len().saturating_sub(1);
            match self.state.selected_result {
                Some(row) if modifiers.shift && down => {
                    self.state.extend_selection((row + 1).min(last));
                }
                Some(row) if modifiers.shift => {
                    self.state.extend_selection(row.saturating_sub(1));
                }
                _ if down => self.state.select_next_result(),
                _ => self.state.select_previous_result(),
            }
        }
        if search_box_focused
            || self.state.is_searching
            || ui.memory(|memory| memory.focused().is_some())
        {
            return;
        }
        let ctx = ui.ctx().clone();
        let mut shell = PlatformGuiShell { ctx: &ctx };
        if enter {
            let action = if modifiers.command {
                GuiResultAction::OpenContainingFolder
            } else {
                GuiResultAction::Open
            };
            self.state.activate_selected_result(&mut shell, action);
        }
        if copy && modifiers.shift {
            self.state
                .activate_selected_result(&mut shell, GuiResultAction::CopyPath);
        } else if copy {
            self.copy_files(&ctx);
        }
        if ui.input(|input| input.key_pressed(egui::Key::Space))
            && let Some(path) = self.state.selected_result_path().map(str::to_owned)
        {
            self.open_preview(&ctx, &path);
        }
        // Shift with Delete means "for good" in Windows. FFinder never does.
        if delete && !modifiers.shift {
            self.ask_to_recycle();
        }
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
        platform_open_file(&windows_path(path))
    }

    fn open_containing_folder(&mut self, path: &str) -> Result<(), String> {
        platform_open_containing_folder(&windows_path(path))
    }

    fn copy_text(&mut self, text: &str) -> Result<(), String> {
        self.ctx.copy_text(windows_path(text));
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

#[cfg(windows)]
fn explorer_for_result(path: &str) -> Result<Command, String> {
    if !ffinder_core_model::is_absolute_filesystem_path(Path::new(path)) {
        return Err("The result has no absolute filesystem path.".into());
    }
    Ok(Command::new(windows_directory()?.join("explorer.exe")))
}

/// Explorer splits its command line at commas outside of quotes, and the
/// standard library only adds quotes for spaces.
#[cfg(windows)]
fn quoted_for_explorer(path: &str) -> Result<String, String> {
    if path.contains('"') {
        return Err("The path contains a quotation mark.".into());
    }
    Ok(format!("\"{path}\""))
}

#[cfg(windows)]
fn windows_directory() -> Result<std::path::PathBuf, String> {
    std::env::var_os("SystemRoot")
        .map(std::path::PathBuf::from)
        .filter(|root| root.is_absolute())
        .ok_or_else(|| "Windows directory is unavailable.".into())
}

fn platform_open_file(path: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        explorer_for_result(path)?
            .raw_arg(quoted_for_explorer(path)?)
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
        use std::os::windows::process::CommandExt;
        explorer_for_result(path)?
            .raw_arg(format!("/select,{}", quoted_for_explorer(path)?))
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

#[must_use]
pub fn app_icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/ffinder.png"))
        .expect("embedded FFinder icon")
}

/// Runs the plain-window GUI app (previous `ffinder-gui.exe` behavior).
pub fn run_gui_app(
    actions: Option<Arc<dyn FileActions>>,
    startup: Option<StartupHandler>,
    explorer: Option<ExplorerHandler>,
    query: Option<String>,
) -> eframe::Result {
    let mut app = match RealGuiIpcClient::default_local_service() {
        Ok(client) => FFinderGuiApp::new_with_periodic_trends(client, false),
        Err(error) => FFinderGuiApp::new_with_periodic_trends(StartupErrorClient { error }, false),
    };
    app.file_actions = actions;
    app.set_startup_handler(startup);
    app.set_explorer_handler(explorer);
    if let Some(query) = query {
        app.search_in_folder(query);
    }
    let viewport = app.viewport();
    eframe::run_native(
        "FFinder",
        window_options(viewport),
        Box::new(move |cc| {
            install_theme(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    )
}

/// Draws with Direct3D 12, see ADR 0008.
#[must_use]
pub fn window_options(viewport: egui::ViewportBuilder) -> eframe::NativeOptions {
    use eframe::egui_wgpu::{SurfaceErrorAction, WgpuConfiguration, WgpuSetupCreateNew};
    eframe::NativeOptions {
        viewport,
        wgpu_options: WgpuConfiguration {
            // Fewer waiting frames keep the content close to the pointer.
            desired_maximum_frame_latency: Some(1),
            wgpu_setup: WgpuSetupCreateNew {
                power_preference: wgpu::PowerPreference::LowPower,
                // The defaults reserve hundreds of megabytes.
                device_descriptor: Arc::new(|_| wgpu::DeviceDescriptor {
                    memory_hints: wgpu::MemoryHints::MemoryUsage,
                    ..Default::default()
                }),
                ..Default::default()
            }
            .into(),
            on_surface_error: Arc::new(|error| match error {
                wgpu::SurfaceError::Lost => SurfaceErrorAction::RecreateSurface,
                _ => SurfaceErrorAction::SkipFrame,
            }),
            ..Default::default()
        },
        ..Default::default()
    }
}

#[derive(Clone)]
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

#[cfg(test)]
mod search_completion_tests {
    use super::*;
    #[test]
    fn late_reply_cannot_clear_a_cancelled_search() {
        let mut state = FFinderGuiState::new();
        state.mark_search_in_progress_for_test("active");
        state.cancel_search(&mut StartupErrorClient {
            error: GuiServiceError::transport("disconnected"),
        });
        state.apply_search_response(Ok(IpcResponse::Search {
            generation: SnapshotGeneration::new(1),
            rows: Vec::new(),
            next_offset: Some(50),
            corrected: None,
        }));
        assert_eq!(state.search_issue(), Some(&GuiSearchIssue::Cancelled));
        assert_eq!(state.next_offset(), None);
    }
}

#[cfg(test)]
mod indexed_columns {
    use super::*;
    use ffinder_core_model::{ItemId, ItemKind};
    use ffinder_query_engine::{
        CancellationToken, PageRequest, QueryEngine, SearchDocument, evaluate_query, parse_query,
    };

    #[test]
    fn search_displays_indexed_metadata_after_an_ipc_round_trip() {
        let times = ffinder_query_engine::FileTimes {
            modified: 1_709_215_500,
            created: 0,
        };
        let engine = QueryEngine::build(
            SnapshotGeneration::new(1),
            vec![
                SearchDocument::new(
                    ItemId::new(1),
                    "C:/work/items/item.txt",
                    "item.txt",
                    ItemKind::File,
                    42,
                    20240229,
                )
                .with_times(times),
                SearchDocument::new(
                    ItemId::new(2),
                    "C:/work/items",
                    "items",
                    ItemKind::Directory,
                    0,
                    20240101,
                ),
            ],
        );
        let page = evaluate_query(
            &engine,
            &parse_query("item").unwrap(),
            PageRequest::new(0, 10),
            &CancellationToken::new(),
        )
        .unwrap();
        let reply = ffinder_ipc::IpcEnvelope::response(
            ffinder_ipc::RequestId::new(1),
            IpcResponse::Search {
                generation: page.generation(),
                rows: page.rows().to_vec(),
                next_offset: None,
                corrected: None,
            },
        );
        let parsed = ffinder_ipc::IpcEnvelope::decode(&reply.encode()).unwrap();
        let ffinder_ipc::IpcPayload::Response(IpcResponse::Search { rows, .. }) = parsed.payload()
        else {
            panic!("expected search")
        };
        let file = row_to_gui_result(&rows[1]);
        assert_eq!(file.size_text, "42 B");
        assert_eq!(file.modified_text, time_text(times.modified));
        assert_eq!(file.modified_text.len(), "2024-02-29 14:05".len());
        assert_eq!(file.created_text, "—");
        assert_eq!(file.kind_text, "Document (TXT)");
        let folder = row_to_gui_result(&rows[0]);
        assert_eq!(folder.kind_text, "Folder");
        assert_eq!(folder.size_text, "42 B");
    }

    #[test]
    fn the_path_column_follows_the_window_and_other_widths_stay() {
        let column = |kind, width| GuiResultColumnPreference::new(kind, true, width);
        let columns = [
            column(GuiResultColumn::Name, 180),
            column(GuiResultColumn::Path, 320),
            column(GuiResultColumn::Size, 80),
        ];
        let mut layout = ResultLayout::default();
        layout.fit(&columns, true, 1000.0);
        assert_eq!(layout.widths, [180.0, 740.0, 80.0]);
        assert!(std::mem::take(&mut layout.changed));
        // The user drags a column. Nothing moves back.
        layout.widths = vec![250.0, 500.0, 80.0];
        layout.fit(&columns, true, 1000.0);
        assert_eq!(layout.widths, [250.0, 500.0, 80.0]);
        assert!(!layout.changed);
        layout.fit(&columns, true, 800.0);
        assert_eq!(layout.widths, [250.0, 470.0, 80.0]);
        // Much smaller and back again.
        layout.fit(&columns, true, 100.0);
        assert_eq!(layout.widths[1], 160.0);
        layout.fit(&columns, true, 800.0);
        assert_eq!(layout.widths, [250.0, 470.0, 80.0]);
        layout.changed = false;
        layout.fit(&columns, false, 800.0);
        assert!(layout.changed);
        assert_eq!(layout.widths, [250.0, 470.0, 80.0]);
    }

    #[cfg(windows)]
    #[test]
    fn explorer_gets_paths_with_commas_in_one_piece() {
        assert_eq!(
            quoted_for_explorer("C:\\a,b.txt").unwrap(),
            "\"C:\\a,b.txt\""
        );
        assert!(quoted_for_explorer("C:\\a\" /root,\"b").is_err());
    }

    #[test]
    fn the_last_visible_column_stays() {
        let mut state = FFinderGuiState::new();
        for preference in state.result_columns.clone() {
            state.set_result_column_visible(preference.column(), false);
        }
        let columns = state.result_columns.iter();
        assert_eq!(columns.filter(|it| it.is_visible()).count(), 1);
    }

    #[test]
    fn sizes_change_unit_at_one_thousand() {
        for (bytes, text) in [
            (0, "0 B"),
            (999, "999 B"),
            (1_000, "1.0 KB"),
            (1_550, "1.6 KB"),
            (999_949, "999.9 KB"),
            (999_950, "1.0 MB"),
            (8_358_770, "8.4 MB"),
            (2_500_000_000, "2.5 GB"),
            (1_000_000_000_000, "1.0 TB"),
            (4_200_000_000_000_000, "4200.0 TB"),
        ] {
            assert_eq!(size_text(bytes), text);
        }
    }

    #[test]
    fn the_interface_font_has_the_sort_arrows() {
        let ctx = egui::Context::default();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            let font = egui::TextStyle::Button.resolve(&ctx.style());
            assert!(
                ctx.fonts(|fonts| { fonts.has_glyphs(&font, &format!("{SORT_UP}{SORT_DOWN}")) })
            );
        });
    }
}

#[cfg(test)]
mod qualification {
    use super::*;
    use egui::accesskit::Role;

    fn render(panel: GuiPanel, scale: f32) -> egui::accesskit::TreeUpdate {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut state = FFinderGuiState::new();
        state.panel = panel;
        state.connection_state = ConnectionState::Connected;
        state.is_searching = true;
        state.folder_roots = (0..9)
            .map(|id| {
                FolderRootStatus::stale(
                    format!("folder-{id}"),
                    format!("C:/documents/{id}"),
                    "example",
                )
            })
            .collect();
        let mut app = FFinderGuiApp::with_state(
            StartupErrorClient {
                error: GuiServiceError::transport("unused"),
            },
            state,
        );
        app.last_refresh_attempt = Some(std::time::Instant::now());
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 800.0) / scale,
            )),
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(scale);
        // The service never answers here, so the search stays active.
        let (_unanswered, replies) = std::sync::mpsc::channel();
        app.search.replies = replies;
        // The height of the status bar is known from the second frame on.
        let _ = ctx.run(input.clone(), |ctx| app.render_frame(ctx));
        let output = ctx.run(input, |ctx| app.render_frame(ctx));
        assert_eq!(output.pixels_per_point, scale);
        output
            .platform_output
            .accesskit_update
            .expect("accessibility tree")
    }

    #[test]
    fn search_and_stop_have_accessible_names_and_fit_at_three_display_scales() {
        for scale in [1.0, 1.5, 2.0] {
            let tree = render(GuiPanel::Search, scale);
            for (role, label) in [
                (Role::TextInput, "Search files and folders"),
                (Role::Button, "Search tips"),
                (Role::Button, "Settings"),
                (Role::Button, "Code"),
                (Role::Button, "Copy path"),
                (Role::Button, "Stop"),
            ] {
                let node = tree
                    .nodes
                    .iter()
                    .map(|(_, n)| n)
                    .find(|n| n.role() == role && n.label() == Some(label))
                    .unwrap_or_else(|| {
                        panic!(
                            "missing {label} at {scale}: {:?}",
                            tree.nodes
                                .iter()
                                .map(|(_, n)| (n.role(), n.label(), n.value()))
                                .collect::<Vec<_>>()
                        )
                    });
                let bounds = node.bounds().expect("control bounds");
                assert!(
                    bounds.x0 >= 0.0
                        && bounds.y0 >= 0.0
                        && bounds.x1 <= 1280.0 / f64::from(scale)
                        && bounds.y1 <= 800.0 / f64::from(scale),
                    "{label}: {bounds:?} at {scale}"
                );
            }
        }
    }

    #[test]
    fn settings_exposes_identifiable_inputs_and_per_folder_actions() {
        let tree = render(GuiPanel::Settings, 1.5);
        for label in [
            "Back to search",
            "Add drives or folders",
            "Rescan all",
            "Rescan C:/documents/0",
            "Pause for 15 min",
            "Pause for 1 hour",
            "Pause until resumed",
            "Edit exclusions for C:/documents/0",
            "Remove C:/documents/0",
            "Name for the search",
        ] {
            assert!(
                tree.nodes.iter().any(|(_, node)| matches!(
                    node.role(),
                    Role::TextInput | Role::Button
                ) && node.label() == Some(label)),
                "missing {label}"
            );
        }
    }
}

#[cfg(test)]
mod responsiveness {
    use super::*;
    use std::sync::{Mutex, mpsc};
    use std::time::Duration;

    #[derive(Clone)]
    struct DelayedClient {
        calls: mpsc::Sender<IpcRequest>,
        gate: Arc<Mutex<mpsc::Receiver<()>>>,
        delay_negotiation: bool,
    }
    impl GuiIpcClient for DelayedClient {
        fn send(&mut self, request: IpcRequest) -> ServiceReply {
            self.calls.send(request.clone()).unwrap();
            let wait = || {
                self.gate
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(3))
                    .unwrap()
            };
            match request {
                IpcRequest::Negotiate { .. } => {
                    if self.delay_negotiation {
                        wait();
                    }
                    Ok(IpcResponse::Negotiated {
                        version: CURRENT_PROTOCOL_VERSION,
                    })
                }
                IpcRequest::Search(_) | IpcRequest::FolderRootRebuild { .. } => {
                    wait();
                    Ok(IpcResponse::Cancelled)
                }
                IpcRequest::Cancel(_) => Ok(IpcResponse::Cancelled),
                _ => Err(GuiServiceError::service_unavailable("test service stopped")),
            }
        }
    }

    fn app(
        delay_negotiation: bool,
    ) -> (FFinderGuiApp, mpsc::Receiver<IpcRequest>, mpsc::Sender<()>) {
        let (calls, received) = mpsc::channel();
        let (release, gate) = mpsc::channel();
        let client = DelayedClient {
            calls,
            gate: Arc::new(Mutex::new(gate)),
            delay_negotiation,
        };
        let mut state = FFinderGuiState::new();
        state.connection_state = ConnectionState::Connected;
        state.set_search_text("example");
        (FFinderGuiApp::with_state(client, state), received, release)
    }

    #[test]
    fn reindex_refreshes_the_list_and_forces_each_location_even_after_errors() {
        let (mut app, _calls, _release) = app(false);
        let (tx, rx) = mpsc::channel();
        app.control.replies = rx;
        let (jobs, pending) = mpsc::sync_channel(1);
        app.control.requests = jobs;
        app.start_reindex();
        app.start_reindex();
        let list = pending.try_recv().unwrap().request;
        assert_eq!(list, IpcRequest::FolderRoots);
        let roots: Vec<_> = ["a", "b", "c"]
            .into_iter()
            .map(|id| FolderRootStatus::stale(id, format!("C:/{id}"), "configured"))
            .collect();
        tx.send((
            list,
            Ok(IpcResponse::FolderRoots {
                roots: roots.clone(),
            }),
        ))
        .unwrap();
        app.receive_background();
        for mut root in roots {
            let request = pending.try_recv().unwrap().request;
            assert_eq!(
                request,
                IpcRequest::FolderRootRebuild {
                    id: root.id.clone(),
                    force: true
                }
            );
            assert!(pending.try_recv().is_err());
            let response = if root.id == "a" {
                IpcResponse::Error {
                    code: IpcErrorCode::PermissionDenied,
                    message: "blocked".into(),
                }
            } else {
                if root.id == "b" {
                    root.detail = Some("partial coverage".into());
                }
                IpcResponse::FolderRootRebuilt {
                    root,
                    generation: SnapshotGeneration::new(9),
                    indexed_entries: 3,
                }
            };
            tx.send((request, Ok(response))).unwrap();
            app.receive_background();
        }
        let notice = app.reindex_notice.unwrap();
        assert!(
            notice.contains("2 of 3")
                && notice.contains("blocked")
                && notice.contains("partial coverage")
        );
        assert!(app.reindex.is_none());
        assert_eq!(pending.try_recv().unwrap().request, IpcRequest::Status);
    }

    #[test]
    fn first_empty_root_list_opens_setup_once_without_submitting_locations() {
        for empty in [true, false] {
            let (mut app, _calls, _release) = app(false);
            app.state.set_search_text("");
            let (tx, rx) = mpsc::channel();
            app.control.replies = rx;
            let (jobs, pending) = mpsc::sync_channel(3);
            app.control.requests = jobs;
            let roots = if empty {
                vec![]
            } else {
                vec![FolderRootStatus::stale("existing", "C:/docs", "ready")]
            };
            tx.send((
                IpcRequest::FolderRoots,
                Ok(IpcResponse::FolderRoots { roots }),
            ))
            .unwrap();
            app.receive_background();
            assert_eq!(app.setup.is_some(), empty);
            if empty {
                app.on_hud_hidden();
                app.on_hud_shown();
                assert_eq!(app.state.panel, GuiPanel::Settings);
                let ctx = egui::Context::default();
                ctx.enable_accesskit();
                app.last_refresh_attempt = Some(std::time::Instant::now());
                let output = ctx.run(egui::RawInput::default(), |ctx| app.render_frame(ctx));
                let tree = output.platform_output.accesskit_update.unwrap();
                for label in ["Additional folders", "Exclusions", "Back to settings"] {
                    assert!(
                        tree.nodes
                            .iter()
                            .any(|(_, node)| node.label() == Some(label)),
                        "missing {label}"
                    );
                }
                assert!(matches!(
                    pending.try_recv().unwrap().request,
                    IpcRequest::Cache(CacheAction::Status)
                ));
                app.setup = None;
                app.state.on_hud_shown();
            }
            tx.send((
                IpcRequest::FolderRoots,
                Ok(IpcResponse::FolderRoots { roots: vec![] }),
            ))
            .unwrap();
            app.receive_background();
            assert!(app.setup.is_none());
            assert!(pending.try_recv().is_err());
        }
    }

    #[test]
    fn the_disk_space_page_does_not_read_a_place_again_at_once() {
        let (mut app, _calls, _release) = app(false);
        let root = |id: &str, path: &str| {
            let mut root = FolderRootStatus::stale(id, path, "ready");
            root.freshness = FolderRootFreshness::Fresh;
            root
        };
        app.state.folder_roots = vec![root("c", "C:/")];
        let (jobs, asked) = mpsc::sync_channel(3);
        app.details.requests = jobs;
        let (answers, replies) = mpsc::channel();
        app.details.replies = replies;
        let ctx = egui::Context::default();
        let reads = |app: &mut FFinderGuiApp, folder: Option<&str>| {
            app.open_space(folder.map(str::to_owned));
            let mut count = 0;
            while let Ok(job) = asked.try_recv() {
                count += 1;
                let answer = IpcResponse::Search {
                    generation: SnapshotGeneration::new(1),
                    rows: vec![],
                    next_offset: None,
                    corrected: None,
                };
                answers.send((job.request, Ok(answer))).unwrap();
                app.drive_space(&ctx);
            }
            count
        };
        assert_eq!(reads(&mut app, None), 1);
        app.state.panel = GuiPanel::Search;
        assert_eq!(reads(&mut app, None), 0);
        assert_eq!(app.state.panel, GuiPanel::Space);
        assert_eq!(reads(&mut app, Some("C:/a")), 1);
        assert_eq!(reads(&mut app, None), 0);
        assert_eq!(reads(&mut app, Some("C:/a")), 0);
        // Another location belongs on the page.
        app.state.folder_roots.push(root("d", "D:/"));
        assert_eq!(reads(&mut app, None), 2);
        // Recycled files change every size.
        app.reload_space_soon();
        assert_eq!(reads(&mut app, Some("C:/a")), 1);
    }

    fn input_frame(app: &mut FFinderGuiApp, ctx: &egui::Context, time: f64, text: &str) {
        let input = egui::RawInput {
            time: Some(time),
            events: if text.is_empty() {
                vec![]
            } else {
                vec![egui::Event::Text(text.into())]
            },
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| app.render_frame(ctx));
    }

    #[test]
    fn keyboard_moves_between_query_and_compact_results_at_multiple_scales() {
        for scale in [1.0, 1.5, 2.0] {
            let (mut app, _calls, _release) = app(false);
            app.last_refresh_attempt = Some(std::time::Instant::now());
            app.state.search_results = vec![GuiSearchResult {
                name: "atlas.txt".into(),
                path: "C:/test/atlas.txt".into(),
                size_text: "9 B".into(),
                modified_text: "2026-12-22 14:05".into(),
                created_text: "2026-12-21 09:30".into(),
                kind_text: "File".into(),
            }];
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let frame = |app: &mut FFinderGuiApp, key: Option<egui::Key>| {
                let mut input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(700.0, 720.0) / scale,
                    )),
                    ..Default::default()
                };
                input
                    .viewports
                    .get_mut(&egui::ViewportId::ROOT)
                    .unwrap()
                    .native_pixels_per_point = Some(scale);
                if let Some(key) = key {
                    input.events.push(egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
                ctx.run(input, |ctx| app.render_frame(ctx))
                    .platform_output
                    .accesskit_update
                    .unwrap()
            };
            frame(&mut app, None);
            let search = egui::Id::new("search_input");
            assert!(ctx.memory(|m| m.has_focus(search)));
            frame(&mut app, Some(egui::Key::ArrowDown));
            assert_eq!(app.state.selected_result(), Some(0));
            assert!(!ctx.memory(|m| m.has_focus(search)));
            let tree = frame(&mut app, Some(egui::Key::Escape));
            assert!(ctx.memory(|m| m.has_focus(search)));
            for label in ["atlas.txt", "C:\\test", "9 B", "2026-12-22 14:05"] {
                let node = tree
                    .nodes
                    .iter()
                    .map(|(_, n)| n)
                    .find(|n| n.role() == egui::accesskit::Role::Label && n.value() == Some(label))
                    .unwrap_or_else(|| panic!("missing {label} at {scale}"));
                let bounds = node.bounds().unwrap();
                assert!(
                    bounds.x0 >= 0.0 && bounds.x1 <= 700.0 / f64::from(scale),
                    "{label}: {bounds:?}"
                );
            }
        }
    }

    fn rows(count: usize) -> Vec<GuiSearchResult> {
        (0..count)
            .map(|index| GuiSearchResult {
                name: format!("example {index}.txt"),
                path: format!("C:/test/example {index}.txt"),
                size_text: "9 B".into(),
                modified_text: String::new(),
                created_text: String::new(),
                kind_text: "File".into(),
            })
            .collect()
    }

    #[test]
    fn scrolling_asks_only_for_the_next_bounded_page_even_past_one_thousand() {
        for (count, scrolled) in [
            (50, true),
            (800, true),
            (800, false),
            (MAX_SEARCH_ROWS, true),
            (5_000, true),
        ] {
            let (mut app, _calls, _release) = app(false);
            let (jobs, pending) = mpsc::sync_channel(1);
            app.search.requests = jobs;
            app.state.search_results = rows(count);
            app.state.result_generation = Some(SnapshotGeneration::new(1));
            app.state.next_offset = Some(count);
            app.state.select_result(3);
            app.load_more(if scrolled { count - 1 } else { 10 });
            let asked = pending.try_recv().ok().map(|job| match job.request {
                IpcRequest::Search(request) => (request.page.offset, request.page.limit),
                other => panic!("unexpected {other:?}"),
            });
            if scrolled {
                let (offset, limit) = asked.expect("next page requested");
                assert_eq!(offset, count);
                assert!((1..=MAX_SEARCH_ROWS).contains(&limit));
            } else {
                assert_eq!(asked, None);
            }
            // The rows and the selection stay while the next page loads.
            assert_eq!(app.state.search_results.len(), count);
            assert_eq!(app.state.selected_result(), Some(3));
        }
    }

    #[test]
    fn typing_keeps_the_old_rows_visible_but_nothing_can_open_them() {
        let (mut app, _calls, _release) = app(false);
        app.last_refresh_attempt = Some(std::time::Instant::now());
        app.state.search_results = rows(3);
        app.state.result_generation = Some(SnapshotGeneration::new(1));
        let ctx = egui::Context::default();
        input_frame(&mut app, &ctx, 0.0, "");
        input_frame(&mut app, &ctx, 0.01, "x");
        assert_eq!(app.previous_rows.len(), 3);
        assert!(app.state.search_results.is_empty());
        let click = |pressed| egui::Event::PointerButton {
            pos: egui::pos2(60.0, 200.0),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let input = egui::RawInput {
            time: Some(0.02),
            events: vec![
                egui::Event::PointerMoved(egui::pos2(60.0, 200.0)),
                click(true),
                click(false),
            ],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| app.render_frame(ctx));
        assert_eq!(app.state.selected_result(), None);
        // An answer without matches replaces them.
        app.pending_search = None;
        app.state.result_generation = Some(SnapshotGeneration::new(1));
        input_frame(&mut app, &ctx, 0.03, "");
        assert!(app.previous_rows.is_empty());
    }

    fn key_frame(
        app: &mut FFinderGuiApp,
        ctx: &egui::Context,
        key: egui::Key,
        modifiers: egui::Modifiers,
    ) {
        let input = egui::RawInput {
            modifiers,
            events: vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| app.render_frame(ctx));
    }

    #[test]
    fn enter_goes_to_the_best_match_and_a_new_visit_replaces_the_query() {
        let (mut app, _calls, _release) = app(false);
        app.last_refresh_attempt = Some(std::time::Instant::now());
        app.state.set_search_text("report");
        app.state.search_results = rows(3);
        app.state.result_generation = Some(SnapshotGeneration::new(1));
        let ctx = egui::Context::default();
        input_frame(&mut app, &ctx, 0.0, "");
        key_frame(&mut app, &ctx, egui::Key::Enter, egui::Modifiers::NONE);
        // Selected, not opened, and the search did not start again.
        assert_eq!(app.state.selected_result(), Some(0));
        assert!(app.state.last_action_issue.is_none());
        assert_eq!(app.state.search_results().len(), 3);

        app.on_hud_hidden();
        app.on_hud_shown();
        input_frame(&mut app, &ctx, 1.0, "");
        input_frame(&mut app, &ctx, 1.1, "x");
        assert_eq!(app.state.search_text, "x");
    }

    #[test]
    fn a_new_shortcut_is_recorded_saved_and_reported_when_taken() {
        let (mut app, _calls, _release) = app(false);
        app.last_refresh_attempt = Some(std::time::Instant::now());
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("profile.ffprofile");
        app.state.set_profile_path(path.to_string_lossy());
        app.enable_shortcut();
        app.state.panel = GuiPanel::Settings;
        assert_eq!(app.wanted_shortcut(), Some((3, 0x46)));

        app.recording_shortcut = true;
        // The old keys must reach the window while it listens.
        assert_eq!(app.wanted_shortcut(), None);
        let ctx = egui::Context::default();
        key_frame(&mut app, &ctx, egui::Key::C, egui::Modifiers::CTRL);
        assert!(app.recording_shortcut);
        let modifiers = egui::Modifiers::CTRL | egui::Modifiers::SHIFT;
        key_frame(&mut app, &ctx, egui::Key::J, modifiers);
        assert!(!app.recording_shortcut);
        assert_eq!(app.wanted_shortcut(), Some((6, 0x4a)));
        assert!(
            std::fs::read_to_string(&path)
                .unwrap()
                .contains("Ctrl+Shift+J")
        );

        app.shortcut_registered(false);
        ctx.enable_accesskit();
        let output = ctx.run(egui::RawInput::default(), |ctx| app.render_frame(ctx));
        let tree = output.platform_output.accesskit_update.unwrap();
        assert!(tree.nodes.iter().any(|(_, node)| {
            node.value()
                .is_some_and(|text| text.starts_with("Another program already uses"))
        }));
    }

    #[test]
    fn a_dragged_column_width_is_saved_except_for_the_folder_column() {
        let (mut app, _calls, _release) = app(false);
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("profile.ffprofile");
        app.state.set_profile_path(path.to_string_lossy());
        let columns: Vec<_> = app.state.result_columns[..3].to_vec();
        app.result_layout.widths = vec![401.6, 700.0, columns[2].width() as f32];
        app.save_dragged_widths(&columns);
        let saved = &app.state.result_columns;
        assert_eq!(saved[0].width(), 402);
        assert_eq!(saved[1].width(), columns[1].width());
        assert_eq!(saved[2], columns[2]);
        assert!(!path.exists(), "drag release must not wait for disk");
        app.result_layout.widths[0] = 406.1;
        let updated = saved[..3].to_vec();
        app.save_dragged_widths(&updated);
        assert!(!path.exists(), "a second drag should coalesce");
        // Exiting during the delay must save the final width.
        app.save_window_geometry();
        let mut restarted = FFinderGuiState::new();
        restarted.set_profile_path(path.to_string_lossy());
        restarted.load_profile();
        assert_eq!(
            restarted.result_column_width(GuiResultColumn::Name),
            Some(406)
        );
        assert_eq!(restarted.result_columns[1], columns[1]);
    }

    #[test]
    fn pinning_and_saving_a_folder_do_not_change_the_active_tab_page_order() {
        let (mut app, _calls, _release) = app(false);
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("profile.ffprofile");
        app.state.set_profile_path(path.to_string_lossy());
        app.state
            .set_sort(GuiSortColumn::Name, SortDirection::Ascending);
        // A tab can have a different order than the saved default.
        let browsing = Some((GuiSortColumn::Modified, SortDirection::Ascending));
        app.state.sort = browsing;
        app.state.search_sort = Some((GuiSortColumn::Size, SortDirection::Descending));
        let first = app.state.prepare_search(0);
        app.toggle_pin("C:/tmp/report.txt");
        app.state.save_current_search_filter("Mine");
        assert_eq!(app.state.prepare_search(50).sort, first.sort);
        assert_eq!(app.state.sort, browsing);
        assert_eq!(app.state.bookmarks.len(), 1);
        assert_eq!(app.state.saved_filters.len(), 1);
    }

    #[test]
    fn a_profile_edit_during_the_drag_delay_preserves_both_changes() {
        let (mut app, _calls, _release) = app(false);
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("profile.ffprofile");
        app.state.set_profile_path(path.to_string_lossy());
        let columns = app.state.result_columns[..3].to_vec();
        app.result_layout.widths = vec![410.0, 700.0, columns[2].width() as f32];
        app.save_dragged_widths(&columns);
        assert!(!path.exists());
        app.state.save_current_search_filter("My search");
        app.save_window_geometry();
        app.state.load_profile();
        assert_eq!(
            app.state.result_column_width(GuiResultColumn::Name),
            Some(410)
        );
        assert_eq!(app.state.saved_filters().len(), 1);
    }

    #[test]
    fn live_search_ignores_whitespace_and_stop_discards_the_timer() {
        let (mut app, calls, _release) = app(false);
        app.last_refresh_attempt = Some(std::time::Instant::now());
        app.state.set_search_text("");
        let ctx = egui::Context::default();
        input_frame(&mut app, &ctx, 0.0, "");
        input_frame(&mut app, &ctx, 0.01, "   ");
        assert!(app.pending_search.is_none());
        input_frame(&mut app, &ctx, 0.25, "src");
        assert!(app.pending_search.is_some());
        app.cancel_active_search();
        input_frame(&mut app, &ctx, 1.0, "");
        assert!(app.pending_search.is_none());
        assert!(!app.state.is_searching());
        assert!(calls.try_recv().is_err());
    }

    #[test]
    fn live_search_manual_submit_bypasses_the_delay_without_sending_twice() {
        let (mut app, calls, release) = app(false);
        app.last_refresh_attempt = Some(std::time::Instant::now());
        app.state.set_search_text("");
        let ctx = egui::Context::default();
        input_frame(&mut app, &ctx, 0.0, "");
        input_frame(&mut app, &ctx, 0.01, "a");
        app.submit_search(0);
        assert!(matches!(
            calls.recv_timeout(Duration::from_secs(1)).unwrap(),
            IpcRequest::Negotiate { .. }
        ));
        assert!(matches!(
            calls.recv_timeout(Duration::from_secs(1)).unwrap(),
            IpcRequest::Search(_)
        ));
        input_frame(&mut app, &ctx, 0.30, "");
        assert!(app.pending_search.is_none());
        assert!(app.state.is_searching());
        assert!(calls.try_recv().is_err());
        release.send(()).unwrap();
    }
    #[test]
    fn live_search_refreshes_when_an_empty_match_set_becomes_outdated() {
        let (mut app, calls, release) = app(false);
        app.last_refresh_attempt = Some(std::time::Instant::now());
        app.state.result_generation = Some(SnapshotGeneration::new(1));
        app.state.status = Some(GuiStatus {
            health: ServiceHealth::Ready,
            generation: Some(SnapshotGeneration::new(1)),
            client_sid: "test".into(),
        });
        let ctx = egui::Context::default();
        input_frame(&mut app, &ctx, 0.0, "");
        assert!(calls.try_recv().is_err());
        app.state.status.as_mut().unwrap().generation = Some(SnapshotGeneration::new(2));
        input_frame(&mut app, &ctx, 0.1, "");
        assert!(matches!(
            calls.recv_timeout(Duration::from_secs(1)).unwrap(),
            IpcRequest::Negotiate { .. }
        ));
        let IpcRequest::Search(request) = calls.recv_timeout(Duration::from_secs(1)).unwrap()
        else {
            panic!("expected refreshed search")
        };
        assert_eq!(request.query, "example");
        assert_eq!(request.page.offset, 0);
        release.send(()).unwrap();
    }
    #[test]
    fn live_search_retries_a_visible_query_on_reconnect_but_respects_stop() {
        let (mut app, calls, release) = app(false);
        app.last_refresh_attempt = Some(std::time::Instant::now());
        let ctx = egui::Context::default();
        app.state.result_generation = Some(SnapshotGeneration::new(1));
        app.state.record_connection_failure();
        input_frame(&mut app, &ctx, 0.0, "");
        assert!(!app.state.has_completed_search());
        assert!(calls.try_recv().is_err());
        app.state.record_connection_success(ServiceHealth::Ready);
        input_frame(&mut app, &ctx, 0.1, "");
        assert!(matches!(
            calls.recv_timeout(Duration::from_secs(1)).unwrap(),
            IpcRequest::Negotiate { .. }
        ));
        assert!(matches!(
            calls.recv_timeout(Duration::from_secs(1)).unwrap(),
            IpcRequest::Search(_)
        ));
        app.cancel_active_search();
        assert!(matches!(
            calls.recv_timeout(Duration::from_secs(1)).unwrap(),
            IpcRequest::Cancel(_)
        ));
        release.send(()).unwrap();
        let _ = app
            .search
            .replies
            .recv_timeout(Duration::from_secs(1))
            .unwrap();
        app.search_stage = None;
        app.state.record_connection_failure();
        input_frame(&mut app, &ctx, 0.2, "");
        app.state.record_connection_success(ServiceHealth::Ready);
        input_frame(&mut app, &ctx, 0.3, "");
        assert!(calls.try_recv().is_err());
        assert!(matches!(
            app.state.search_issue(),
            Some(GuiSearchIssue::Cancelled)
        ));
    }

    #[test]
    fn live_search_preserves_selection_by_path_only_while_present() {
        let mut state = FFinderGuiState::new();
        let reply = |generation, paths: &[&str]| {
            Ok(IpcResponse::Search {
                generation: SnapshotGeneration::new(generation),
                rows: paths
                    .iter()
                    .enumerate()
                    .map(|(i, path)| {
                        ffinder_query_engine::SearchResultRow::new(
                            ffinder_core_model::ItemId::new(i as u64 + 1),
                            *path,
                        )
                    })
                    .collect(),
                next_offset: None,
                corrected: None,
            })
        };
        state.prepare_search(0);
        state.apply_search_response(reply(1, &["C:/b.txt"]));
        state.select_result(0);
        state.prepare_search(0);
        state.apply_search_response(reply(2, &["C:/a.txt", "C:/b.txt"]));
        assert_eq!(state.selected_result_path(), Some("C:/b.txt"));
        state.prepare_search(0);
        state.apply_search_response(reply(3, &["C:/a.txt", "C:/c.txt"]));
        assert_eq!(state.selected_result_path(), None);
    }
    #[test]
    fn live_search_coalesces_typed_filters_without_enter() {
        let (mut app, calls, release) = app(false);
        app.last_refresh_attempt = Some(std::time::Instant::now());
        app.state.set_search_text("");
        let ctx = egui::Context::default();
        input_frame(&mut app, &ctx, 0.0, "");
        input_frame(&mut app, &ctx, 0.01, "report");
        input_frame(&mut app, &ctx, 0.08, " ext:");
        input_frame(&mut app, &ctx, 0.15, "pdf");
        input_frame(&mut app, &ctx, 0.20, "");
        assert_eq!(app.state.search_text(), "report ext:pdf");
        assert!(calls.try_recv().is_err());
        input_frame(&mut app, &ctx, 0.30, "");
        assert!(matches!(
            calls.recv_timeout(Duration::from_secs(1)).unwrap(),
            IpcRequest::Negotiate { .. }
        ));
        let IpcRequest::Search(request) = calls.recv_timeout(Duration::from_secs(1)).unwrap()
        else {
            panic!("expected search")
        };
        assert_eq!(request.query, "report ext:pdf");
        assert_eq!(request.page.offset, 0);
        release.send(()).unwrap();
    }

    #[test]
    fn live_search_cancels_the_old_query_and_keeps_only_the_latest_edit() {
        let (mut app, calls, release) = app(false);
        app.last_refresh_attempt = Some(std::time::Instant::now());
        let ctx = egui::Context::default();
        input_frame(&mut app, &ctx, 0.0, "");
        app.submit_search(0);
        let _ = calls.recv_timeout(Duration::from_secs(1)).unwrap();
        let IpcRequest::Search(first) = calls.recv_timeout(Duration::from_secs(1)).unwrap() else {
            panic!("expected search")
        };
        input_frame(&mut app, &ctx, 0.01, "a");
        let IpcRequest::Cancel(cancel) = calls.recv_timeout(Duration::from_secs(1)).unwrap() else {
            panic!("expected cancellation")
        };
        assert_eq!(Some(cancel.cancellation_id), first.cancellation_id);
        input_frame(&mut app, &ctx, 0.20, "");
        input_frame(&mut app, &ctx, 0.25, "b");
        input_frame(&mut app, &ctx, 0.45, "");
        input_frame(&mut app, &ctx, 0.50, "c");
        release.send(()).unwrap();
        for i in 0..100 {
            input_frame(&mut app, &ctx, 0.70 + i as f64 / 100.0, "");
            if matches!(calls.try_recv(), Ok(IpcRequest::Negotiate { .. })) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let IpcRequest::Search(last) = calls.recv_timeout(Duration::from_secs(1)).unwrap() else {
            panic!("expected final search")
        };
        assert_eq!(last.query, "exampleabc");
        assert!(app.state.search_issue().is_none());
        release.send(()).unwrap();
    }
    #[test]
    fn stop_during_negotiation_prevents_search_dispatch() {
        let (mut app, calls, release) = app(true);
        app.submit_search(0);
        assert!(matches!(
            calls.recv_timeout(Duration::from_secs(1)).unwrap(),
            IpcRequest::Negotiate { .. }
        ));
        app.cancel_active_search();
        release.send(()).unwrap();
        let (_, reply) = app
            .search
            .replies
            .recv_timeout(Duration::from_secs(1))
            .unwrap();
        assert_eq!(reply, Ok(IpcResponse::Cancelled));
        assert!(calls.try_recv().is_err());
    }

    #[test]
    fn stop_reaches_service_while_rebuild_and_search_are_blocked() {
        let (mut app, calls, release) = app(false);
        app.submit_control(IpcRequest::FolderRootRebuild {
            id: "docs".into(),
            force: true,
        });
        app.submit_search(0);
        let requests = (0..4)
            .map(|_| calls.recv_timeout(Duration::from_secs(1)).unwrap())
            .collect::<Vec<_>>();
        assert!(requests.iter().any(|r| matches!(r, IpcRequest::Search(_))));
        app.refresh_status();
        assert!(app.deferred_refresh);
        app.cancel_active_search();
        assert!(matches!(
            calls.recv_timeout(Duration::from_secs(1)).unwrap(),
            IpcRequest::Cancel(_)
        ));
        assert!(!app.state.is_searching());
        release.send(()).unwrap();
        release.send(()).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while app.state.actions_enabled() {
            app.receive_background();
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!app.deferred_refresh);
    }
}
