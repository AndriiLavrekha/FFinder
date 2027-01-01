#![forbid(unsafe_code)]
//! Shared read-only API facade for FFinder (ADR 0018).
//!
//! Exposes FFinder's IPC 9 metadata index and isolated read-only local tools
//! behind explicit opt-in capability gates, authoritative `--root` path
//! containment, index exclusion enforcement, strict resource caps, and zero
//! mutating operations.

pub mod content;
pub mod scope;

pub use scope::{
    ApiPolicy, DEFAULT_ARCHIVE_LIMIT, DEFAULT_MAX_ARCHIVE_ENTRIES, DEFAULT_MAX_CONTENT_CANDIDATES,
    DEFAULT_MAX_CONTENT_HITS, DEFAULT_MAX_CONTENT_TOTAL_BYTES, DEFAULT_MAX_PLAIN_FILE_BYTES,
    DEFAULT_MAX_SEARCH_LIMIT, DEFAULT_MAX_SNIPPET_CHARS, DEFAULT_SEARCH_LIMIT,
    MAX_ARCHIVE_ENTRIES_CEILING, MAX_CONTENT_CANDIDATES_CEILING, MAX_CONTENT_HITS_CEILING,
    MAX_DOC_FILE_BYTES, MAX_NEEDLE_BYTES, MAX_PLAIN_FILE_BYTES_CEILING, MAX_SCOPE_SCAN_PAGES,
    MAX_SEARCH_LIMIT_CEILING, MAX_TAG_RESULT_LIMIT, SCOPE_RAW_PAGE_SIZE, escape_display,
    fold_windows_path, normalize_local_root, path_within_root,
};

use content::{
    CandidateKind, classify_extension, read_bounded_bytes, search_extracted_text,
    search_plain_reader,
};
use ffinder_core_model::ItemKind;
use ffinder_folder_index::{FolderRule, parse_exclusions, path_matches_exclusions};
use ffinder_ipc::{
    CURRENT_PROTOCOL_VERSION, FolderRootFreshness, FolderRootStatus, IpcRequest, IpcResponse,
    PageSpec, SearchRequest, ServiceHealth, StatusResponse, VolumeFreshness, scan_notice,
};
use ffinder_query_engine::{
    ClientQuerySplit, SearchResultRow, SortField, SortOrder, parse_query, split_client_query,
};
use ffinder_user_profile::collections::FileStamp;
use ffinder_user_profile::tags::TagCatalog;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::path::Path;
use std::sync::atomic::AtomicBool;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApiErrorCode {
    InvalidArgument,
    PermissionDenied,
    NotFound,
    ServiceUnavailable,
    LimitExceeded,
    Internal,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ApiError {
    pub code: ApiErrorCode,
    pub message: String,
}

impl ApiError {
    #[must_use]
    pub fn new(code: ApiErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    #[must_use]
    pub fn invalid_argument(message: impl Into<String>) -> Self {
        Self::new(ApiErrorCode::InvalidArgument, message)
    }

    #[must_use]
    pub fn permission_denied(message: impl Into<String>) -> Self {
        Self::new(ApiErrorCode::PermissionDenied, message)
    }

    #[must_use]
    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(ApiErrorCode::NotFound, message)
    }

    #[must_use]
    pub fn service_unavailable(message: impl Into<String>) -> Self {
        Self::new(ApiErrorCode::ServiceUnavailable, message)
    }

    #[must_use]
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(ApiErrorCode::Internal, message)
    }
}

/// Read-only IPC 9 client boundary. Never exposes mutating requests.
pub trait IndexClient {
    fn send(&mut self, request: IpcRequest) -> Result<IpcResponse, ApiError>;
}

/// Host-verified document extraction outcome (decoupled from GUI crate).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExtractedDocument {
    pub text: String,
    pub part_label: String,
    pub complete: bool,
    pub excerpt_truncated: bool,
    pub status_note: Option<String>,
}

/// Host-verified archive member metadata (decoupled from GUI crate).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ArchiveMemberInfo {
    pub ordinal: u32,
    pub name: String,
    pub compressed_size: u64,
    pub uncompressed_size: u64,
    pub crc32: u32,
    pub method: u16,
    pub is_dir: bool,
    pub is_symlink_or_special: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unsupported_reason: Option<String>,
}

/// Host-verified read-only archive listing.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ArchiveListingInfo {
    pub read_only: bool,
    pub entry_count: usize,
    pub members: Vec<ArchiveMemberInfo>,
    pub warnings: Vec<String>,
    pub complete: bool,
}

/// Narrow host-side capability trait for verified local reads.
pub trait LocalToolHost {
    fn open_verified_file(
        &self,
        path: &Path,
        max_bytes: u64,
    ) -> Result<(File, FileStamp), ApiError>;
    fn extract_document(
        &self,
        ext: &str,
        bytes: &[u8],
        cancel: &AtomicBool,
    ) -> Result<ExtractedDocument, ApiError>;
    fn inspect_archive(
        &self,
        path: &Path,
        read_only: bool,
        cancel: &AtomicBool,
    ) -> Result<ArchiveListingInfo, ApiError>;
    fn read_tags(&self) -> Result<TagCatalog, ApiError>;
    fn is_private_data(&self, path: &Path) -> bool;
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FolderRootInfo {
    pub id: String,
    pub path: String,
    pub freshness: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct VolumeInfo {
    pub root: String,
    pub freshness: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dirty_reason: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct IndexStatusResponse {
    pub health: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub generation: Option<u64>,
    pub volumes: Vec<VolumeInfo>,
    pub folder_roots: Vec<FolderRootInfo>,
    pub scoped_roots: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ListRootsResponse {
    pub folder_roots: Vec<FolderRootInfo>,
    pub volumes: Vec<VolumeInfo>,
    pub scoped_roots: Vec<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApiSortField {
    Name,
    Path,
    Size,
    Modified,
    Created,
    Kind,
    Relevance,
}

impl From<ApiSortField> for SortField {
    fn from(value: ApiSortField) -> Self {
        match value {
            ApiSortField::Name => Self::Name,
            ApiSortField::Path => Self::Path,
            ApiSortField::Size => Self::Size,
            ApiSortField::Modified => Self::Modified,
            ApiSortField::Created => Self::Created,
            ApiSortField::Kind => Self::Kind,
            ApiSortField::Relevance => Self::Relevance,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchFilesRequest {
    pub query: String,
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub offset: Option<usize>,
    #[serde(default)]
    pub sort: Option<ApiSortField>,
    #[serde(default)]
    pub descending: Option<bool>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FileEntry {
    pub path: String,
    pub display_name: String,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modified_yyyymmdd: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_yyyymmdd: Option<u32>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SearchFilesResponse {
    pub query: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub generation: Option<u64>,
    pub corrected: bool,
    pub total_returned: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_offset: Option<usize>,
    pub truncated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stale_warning: Option<String>,
    pub items: Vec<FileEntry>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchContentRequest {
    pub needle: String,
    #[serde(default)]
    pub case_sensitive: Option<bool>,
    #[serde(default)]
    pub paths: Option<Vec<String>>,
    #[serde(default)]
    pub query: Option<String>,
    #[serde(default)]
    pub max_files: Option<usize>,
    #[serde(default)]
    pub max_hits: Option<usize>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ContentHitEntry {
    pub path: String,
    pub line: usize,
    pub snippet: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part_label: Option<String>,
    pub complete: bool,
    pub excerpt_truncated: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SearchContentResponse {
    pub needle: String,
    pub searched_files: usize,
    pub skipped_files: usize,
    pub skipped_excluded: usize,
    pub bytes_read: u64,
    pub truncated: bool,
    pub warnings: Vec<String>,
    pub hits: Vec<ContentHitEntry>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InspectArchiveRequest {
    pub path: String,
    #[serde(default)]
    pub name_filter: Option<String>,
    #[serde(default)]
    pub offset: Option<usize>,
    #[serde(default)]
    pub limit: Option<usize>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct InspectArchiveResponse {
    pub path: String,
    pub read_only: bool,
    pub entry_count: usize,
    pub complete: bool,
    pub warnings: Vec<String>,
    pub truncated: bool,
    pub members: Vec<ArchiveMemberInfo>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TagInfo {
    pub id: u64,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    pub binding_count: usize,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ListTagsResponse {
    pub tags: Vec<TagInfo>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchByTagRequest {
    pub tag: String,
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub offset: Option<usize>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TaggedPathEntry {
    pub path: String,
    pub display_name: String,
    pub size_bytes: u64,
    pub directory: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SearchByTagResponse {
    pub tag: String,
    pub total_matched: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_offset: Option<usize>,
    pub items: Vec<TaggedPathEntry>,
}

/// Read-only API controller enforcing policy, scoping, exclusions, and IPC 9
/// negotiation.
pub struct ReadOnlyApi<C: IndexClient, H: LocalToolHost> {
    client: C,
    host: H,
    policy: ApiPolicy,
    negotiated: bool,
}

struct ExclusionState {
    rules: Vec<(String, Vec<FolderRule>)>,
    uncheckable_roots: Vec<String>,
    uncheckable_all: bool,
    warning: Option<String>,
}

impl<C: IndexClient, H: LocalToolHost> ReadOnlyApi<C, H> {
    #[must_use]
    pub fn new(client: C, host: H, policy: ApiPolicy) -> Self {
        Self {
            client,
            host,
            policy,
            negotiated: false,
        }
    }

    #[must_use]
    pub fn policy(&self) -> &ApiPolicy {
        &self.policy
    }

    fn ensure_negotiated(&mut self) -> Result<(), ApiError> {
        if self.negotiated {
            return Ok(());
        }
        let resp = self.client.send(IpcRequest::Negotiate {
            client_min_version: CURRENT_PROTOCOL_VERSION,
            client_max_version: CURRENT_PROTOCOL_VERSION,
        })?;
        match resp {
            IpcResponse::Negotiated { version } if version == CURRENT_PROTOCOL_VERSION => {
                self.negotiated = true;
                Ok(())
            }
            IpcResponse::Error { message, .. } => Err(ApiError::service_unavailable(message)),
            _ => Err(ApiError::service_unavailable(
                "FFinder service protocol version is incompatible.",
            )),
        }
    }

    fn send_read_only(&mut self, request: IpcRequest) -> Result<IpcResponse, ApiError> {
        debug_assert!(matches!(
            request,
            IpcRequest::Status
                | IpcRequest::FolderRoots
                | IpcRequest::FolderExclusions {
                    exclusions: None,
                    ..
                }
                | IpcRequest::Search(_)
        ));
        self.ensure_negotiated()?;
        let resp = self.client.send(request)?;
        if let IpcResponse::Error { message, .. } = resp {
            return Err(ApiError::internal(message));
        }
        Ok(resp)
    }

    fn fetch_status(&mut self) -> Result<StatusResponse, ApiError> {
        match self.send_read_only(IpcRequest::Status)? {
            IpcResponse::Status(s) => Ok(s),
            _ => Err(ApiError::internal("Unexpected status response.")),
        }
    }

    fn fetch_folder_roots(&mut self) -> Result<Vec<FolderRootStatus>, ApiError> {
        match self.send_read_only(IpcRequest::FolderRoots)? {
            IpcResponse::FolderRoots { roots } => Ok(roots),
            _ => Err(ApiError::internal("Unexpected folder roots response.")),
        }
    }

    fn stale_warning(&mut self) -> Result<Option<String>, ApiError> {
        let status = self.fetch_status()?;
        let roots = self.fetch_folder_roots()?;
        let mut parts = Vec::new();
        match status.health {
            ServiceHealth::Starting => parts.push("index is still starting or scanning".to_owned()),
            ServiceHealth::RebuildRequired => parts.push("index requires rebuild".to_owned()),
            ServiceHealth::Ready => {}
        }
        if status
            .volume_statuses
            .iter()
            .any(|v| v.freshness != VolumeFreshness::Fresh)
        {
            parts.push("one or more volumes are replaying or stale".to_owned());
        }
        let visible = roots.iter().filter(|root| self.root_visible(root));
        parts.extend(scan_notice(visible).map(|notice| escape_display(&notice)));
        Ok((!parts.is_empty()).then(|| parts.join("; ")))
    }

    fn root_visible(&self, root: &FolderRootStatus) -> bool {
        self.policy.root_overlaps_scope(&root.path)
            && !self.host.is_private_data(Path::new(&root.path))
    }

    fn map_roots(&self, roots: &[FolderRootStatus]) -> Vec<FolderRootInfo> {
        roots
            .iter()
            .filter(|r| self.root_visible(r))
            .map(|r| FolderRootInfo {
                id: r.id.clone(),
                path: escape_display(&r.path),
                freshness: match r.freshness {
                    FolderRootFreshness::Fresh => "fresh".into(),
                    FolderRootFreshness::Stale => "stale".into(),
                    FolderRootFreshness::Offline => "offline".into(),
                },
                detail: r.detail.as_deref().map(escape_display),
            })
            .collect()
    }

    fn map_volumes(&self, status: &StatusResponse) -> Vec<VolumeInfo> {
        status
            .volume_statuses
            .iter()
            .filter(|v| self.policy.root_overlaps_scope(&v.root))
            .map(|v| VolumeInfo {
                root: escape_display(&v.root),
                freshness: match v.freshness {
                    VolumeFreshness::Fresh => "fresh".into(),
                    VolumeFreshness::Replaying => "replaying".into(),
                    VolumeFreshness::Dirty => "dirty".into(),
                    VolumeFreshness::RebuildRequired => "rebuild_required".into(),
                },
                dirty_reason: v.dirty_reason.as_deref().map(escape_display),
            })
            .collect()
    }

    pub fn index_status(&mut self) -> Result<IndexStatusResponse, ApiError> {
        let status = self.fetch_status()?;
        let roots = self.fetch_folder_roots()?;
        Ok(IndexStatusResponse {
            health: match status.health {
                ServiceHealth::Starting => "starting".into(),
                ServiceHealth::Ready => "ready".into(),
                ServiceHealth::RebuildRequired => "rebuild_required".into(),
            },
            generation: status
                .generation
                .map(ffinder_core_model::SnapshotGeneration::get),
            volumes: self.map_volumes(&status),
            folder_roots: self.map_roots(&roots),
            scoped_roots: self.policy.allowed_roots.clone(),
        })
    }

    pub fn list_roots(&mut self) -> Result<ListRootsResponse, ApiError> {
        let status = self.fetch_status()?;
        let roots = self.fetch_folder_roots()?;
        Ok(ListRootsResponse {
            folder_roots: self.map_roots(&roots),
            volumes: self.map_volumes(&status),
            scoped_roots: self.policy.allowed_roots.clone(),
        })
    }

    /// The index separates folders with `/`. Scope checks, tags and the paths
    /// that a client sends back use `\`.
    fn native_path(row: &SearchResultRow) -> String {
        row.path().replace('/', r"\")
    }

    /// One call looks only at the first matches, so a single root is also part
    /// of the query. `path_permitted` still decides about every row.
    fn scoped_query(&self, query: String) -> Result<String, ApiError> {
        match self.policy.allowed_roots.as_slice() {
            [root] => Ok(format!("{query} within:\"{root}\"")),
            _ if query.trim().is_empty() => {
                Err(ApiError::invalid_argument("query must not be empty."))
            }
            _ => Ok(query),
        }
    }

    fn path_permitted(&self, path: &str) -> bool {
        self.policy.path_allowed(path) && !self.host.is_private_data(Path::new(path))
    }

    fn row_to_entry(row: &SearchResultRow) -> FileEntry {
        let path = Self::native_path(row);
        let display_name = escape_display(
            Path::new(&path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(&path),
        );
        let (kind, size_bytes, modified_yyyymmdd, created_yyyymmdd) = match row.metadata() {
            Some(m) => (
                match m.kind {
                    ItemKind::File => "file",
                    ItemKind::Directory => "directory",
                    ItemKind::Other => "other",
                }
                .to_owned(),
                Some(m.size_bytes),
                (m.modified_yyyymmdd > 0).then_some(m.modified_yyyymmdd),
                m.times.created_yyyymmdd(),
            ),
            None => ("unknown".into(), None, None, None),
        };
        FileEntry {
            path: escape_display(&path),
            display_name,
            kind,
            size_bytes,
            modified_yyyymmdd,
            created_yyyymmdd,
        }
    }

    /// Also returns whether matches were left unread.
    fn search_raw_paths(
        &mut self,
        query: String,
        limit: usize,
    ) -> Result<(Vec<String>, bool, Option<String>), ApiError> {
        let split = split_client_query(&query);
        let (meta_query, tag_clauses) = match split {
            ClientQuerySplit::Ordinary => {
                if !query.trim().is_empty() {
                    parse_query(&query).map_err(|d| {
                        ApiError::invalid_argument(format!("Invalid query: {}", d.kind()))
                    })?;
                }
                (query, Vec::new())
            }
            ClientQuerySplit::Local(local) => {
                if local.content.is_some() {
                    return Err(ApiError::invalid_argument(
                        "content: clauses are not allowed in search_content query.",
                    ));
                }
                if !self.policy.allow_tags {
                    return Err(ApiError::permission_denied(
                        "tag: queries require --allow-tags.",
                    ));
                }
                if !local.metadata_query.trim().is_empty() {
                    parse_query(&local.metadata_query).map_err(|d| {
                        ApiError::invalid_argument(format!("Invalid query: {}", d.kind()))
                    })?;
                }
                (
                    local.metadata_query,
                    local.tags.into_iter().map(|c| c.value).collect(),
                )
            }
            ClientQuerySplit::Incomplete(diag) | ClientQuerySplit::Diagnostic(diag) => {
                return Err(ApiError::invalid_argument(diag.message));
            }
        };
        let tag_filter = self.resolve_tag_filter(&tag_clauses)?;
        let stale_warning = self.stale_warning()?;
        if let Some(allowed_set) = &tag_filter
            && meta_query.trim().is_empty()
        {
            let mut paths: Vec<String> = self
                .host
                .read_tags()?
                .bindings
                .into_iter()
                .filter(|b| allowed_set.contains(&fold_windows_path(&b.path)))
                .map(|b| b.path)
                .collect();
            paths.sort_by_key(|a| fold_windows_path(a));
            paths.dedup_by(|a, b| fold_windows_path(a) == fold_windows_path(b));
            paths.truncate(limit);
            return Ok((paths, false, stale_warning));
        }
        let meta_query = self.scoped_query(meta_query)?;
        let mut out = Vec::new();
        let mut raw_offset = 0usize;
        for _ in 0..MAX_SCOPE_SCAN_PAGES {
            let IpcResponse::Search {
                rows,
                next_offset: raw_next,
                ..
            } = self.send_read_only(IpcRequest::Search(SearchRequest {
                query: meta_query.clone(),
                page: PageSpec {
                    offset: raw_offset,
                    limit: SCOPE_RAW_PAGE_SIZE,
                },
                cancellation_id: None,
                sort: Some(SortOrder {
                    field: SortField::Relevance,
                    descending: false,
                }),
                preferred: Vec::new(),
            }))?
            else {
                return Err(ApiError::internal("Unexpected search response."));
            };
            for row in rows {
                let p = Self::native_path(&row);
                if !self.path_permitted(&p) {
                    continue;
                }
                if let Some(allowed_set) = &tag_filter
                    && !allowed_set.contains(&fold_windows_path(&p))
                {
                    continue;
                }
                out.push(p);
                if out.len() >= limit {
                    return Ok((out, false, stale_warning));
                }
            }
            match raw_next {
                Some(next) if next > raw_offset => raw_offset = next,
                _ => return Ok((out, false, stale_warning)),
            }
        }
        Ok((out, true, stale_warning))
    }

    fn resolve_tag_filter(
        &self,
        tag_clauses: &[String],
    ) -> Result<Option<HashSet<String>>, ApiError> {
        if tag_clauses.is_empty() {
            return Ok(None);
        }
        let catalog = self.host.read_tags()?;
        let mut required_ids = Vec::new();
        for name in tag_clauses {
            let target = name.to_lowercase();
            let Some(tag) = catalog
                .tags
                .iter()
                .find(|t| t.name.to_lowercase() == target)
            else {
                return Ok(Some(HashSet::new()));
            };
            required_ids.push(tag.id);
        }
        let matching: HashSet<String> = catalog
            .bindings
            .iter()
            .filter(|b| {
                self.path_permitted(&b.path) && required_ids.iter().all(|id| b.tag_ids.contains(id))
            })
            .map(|b| fold_windows_path(&b.path))
            .collect();
        Ok(Some(matching))
    }

    pub fn search_files(
        &mut self,
        req: SearchFilesRequest,
    ) -> Result<SearchFilesResponse, ApiError> {
        let limit = self.policy.effective_search_limit(req.limit);
        let offset = req.offset.unwrap_or(0);
        let split = split_client_query(&req.query);
        let (meta_query, tag_clauses) = match split {
            ClientQuerySplit::Ordinary => {
                if !req.query.trim().is_empty() {
                    parse_query(&req.query).map_err(|d| {
                        ApiError::invalid_argument(format!("Invalid query: {}", d.kind()))
                    })?;
                }
                (req.query.clone(), Vec::new())
            }
            ClientQuerySplit::Local(local) => {
                if local.content.is_some() {
                    return Err(ApiError::invalid_argument(
                        "content: clauses are not allowed in search_files; use search_content when enabled.",
                    ));
                }
                if !self.policy.allow_tags {
                    return Err(ApiError::permission_denied(
                        "tag: queries require --allow-tags.",
                    ));
                }
                if !local.metadata_query.trim().is_empty() {
                    parse_query(&local.metadata_query).map_err(|d| {
                        ApiError::invalid_argument(format!("Invalid query: {}", d.kind()))
                    })?;
                }
                (
                    local.metadata_query,
                    local.tags.into_iter().map(|c| c.value).collect(),
                )
            }
            ClientQuerySplit::Incomplete(diag) | ClientQuerySplit::Diagnostic(diag) => {
                return Err(ApiError::invalid_argument(diag.message));
            }
        };

        let sort_order = req.sort.map(|field| SortOrder {
            field: field.into(),
            descending: req.descending.unwrap_or(false),
        });

        let tag_loaded: Option<(TagCatalog, HashSet<String>)> = if tag_clauses.is_empty() {
            None
        } else {
            let catalog = self.host.read_tags()?;
            let mut required_ids = Vec::new();
            for name in &tag_clauses {
                let target = name.to_lowercase();
                let Some(tag) = catalog
                    .tags
                    .iter()
                    .find(|t| t.name.to_lowercase() == target)
                else {
                    return Ok(SearchFilesResponse {
                        query: req.query,
                        generation: None,
                        corrected: false,
                        total_returned: 0,
                        next_offset: None,
                        truncated: false,
                        stale_warning: None,
                        items: Vec::new(),
                    });
                };
                required_ids.push(tag.id);
            }
            let matching: HashSet<String> = catalog
                .bindings
                .iter()
                .filter(|b| {
                    self.path_permitted(&b.path)
                        && required_ids.iter().all(|id| b.tag_ids.contains(id))
                })
                .map(|b| fold_windows_path(&b.path))
                .collect();
            Some((catalog, matching))
        };

        // Pure tag queries need no IPC call or redundant TagCatalog reload.
        if let Some((catalog, allowed_set)) = &tag_loaded
            && meta_query.trim().is_empty()
        {
            let mut paths: Vec<String> = catalog
                .bindings
                .iter()
                .filter(|b| allowed_set.contains(&fold_windows_path(&b.path)))
                .map(|b| b.path.clone())
                .collect();
            paths.sort_by_key(|a| fold_windows_path(a));
            paths.dedup_by(|a, b| fold_windows_path(a) == fold_windows_path(b));
            let slice: Vec<FileEntry> = paths
                .iter()
                .skip(offset)
                .take(limit)
                .map(|p| FileEntry {
                    path: escape_display(p),
                    display_name: escape_display(
                        Path::new(p)
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or(p),
                    ),
                    kind: "tagged".into(),
                    size_bytes: None,
                    modified_yyyymmdd: None,
                    created_yyyymmdd: None,
                })
                .collect();
            let next_offset = (offset.saturating_add(slice.len()) < paths.len())
                .then_some(offset.saturating_add(slice.len()));
            return Ok(SearchFilesResponse {
                query: req.query,
                generation: None,
                corrected: false,
                total_returned: slice.len(),
                next_offset,
                truncated: false,
                stale_warning: None,
                items: slice,
            });
        }
        let tag_filter = tag_loaded.map(|(_, set)| set);
        let meta_query = self.scoped_query(meta_query)?;

        let stale_warning = self.stale_warning()?;

        // Authoritative post-IPC scoping: never trust query text alone for containment.
        let filtering = !self.policy.allowed_roots.is_empty() || tag_filter.is_some();
        let scan_from_zero = filtering || offset < MAX_SCOPE_SCAN_PAGES * SCOPE_RAW_PAGE_SIZE;
        let mut raw_offset = if scan_from_zero { 0 } else { offset };
        let mut skipped_matching = if scan_from_zero { 0 } else { offset };
        let mut items = Vec::new();
        let mut generation = None;
        let mut corrected = false;
        let mut truncated = false;
        let mut next_offset = None;

        for page_idx in 0..MAX_SCOPE_SCAN_PAGES {
            let request = IpcRequest::Search(SearchRequest {
                query: meta_query.clone(),
                page: PageSpec {
                    offset: raw_offset,
                    limit: SCOPE_RAW_PAGE_SIZE,
                },
                cancellation_id: None,
                sort: sort_order,
                // Never leak opened-file ranking history to API/MCP clients.
                preferred: Vec::new(),
            });
            let IpcResponse::Search {
                generation: page_gen,
                rows,
                next_offset: raw_next,
                corrected: page_corrected,
            } = self.send_read_only(request)?
            else {
                return Err(ApiError::internal("Unexpected search response."));
            };
            if let Some(prev) = generation
                && prev != page_gen.get()
            {
                truncated = true;
                break;
            }
            generation = Some(page_gen.get());
            corrected |= page_corrected.is_some();
            for row in &rows {
                let p = Self::native_path(row);
                if !self.path_permitted(&p) {
                    continue;
                }
                if let Some(allowed_set) = &tag_filter
                    && !allowed_set.contains(&fold_windows_path(&p))
                {
                    continue;
                }
                if skipped_matching < offset {
                    skipped_matching = skipped_matching.saturating_add(1);
                    continue;
                }
                if items.len() >= limit {
                    // Lookahead confirmed at least one more permitted row exists.
                    next_offset = Some(offset.saturating_add(items.len()));
                    break;
                }
                items.push(Self::row_to_entry(row));
            }
            if next_offset.is_some() {
                break;
            }
            match raw_next {
                Some(next) if next > raw_offset => {
                    raw_offset = next;
                    if page_idx + 1 == MAX_SCOPE_SCAN_PAGES {
                        truncated = true;
                    }
                }
                _ => break,
            }
        }
        Ok(SearchFilesResponse {
            query: req.query,
            generation,
            corrected,
            total_returned: items.len(),
            next_offset,
            truncated,
            stale_warning,
            items,
        })
    }

    fn load_exclusions_if_available(&mut self) -> ExclusionState {
        let roots = match self.fetch_folder_roots() {
            Ok(r) => r,
            Err(_) => {
                return ExclusionState {
                    rules: Vec::new(),
                    uncheckable_roots: Vec::new(),
                    uncheckable_all: false,
                    warning: Some(
                        "FFinder background service is offline; folder-root index exclusions could not be checked."
                            .into(),
                    ),
                };
            }
        };
        let mut rules_out = Vec::new();
        let mut uncheckable_roots = Vec::new();
        let mut uncheckable_all = false;
        let mut warned = false;
        for root in roots {
            let stripped = root.path.strip_prefix(r"\\?\").unwrap_or(&root.path);
            let Ok(norm_root) = normalize_local_root(stripped) else {
                uncheckable_all = true;
                warned = true;
                continue;
            };
            if !self.policy.root_overlaps_scope(&norm_root) {
                continue;
            }
            match self.send_read_only(IpcRequest::FolderExclusions {
                id: root.id,
                exclusions: None,
            }) {
                Ok(IpcResponse::FolderExclusions { exclusions, .. }) => {
                    match parse_exclusions(&exclusions) {
                        Ok(rules) => {
                            if !rules.is_empty() {
                                rules_out.push((norm_root, rules));
                            }
                        }
                        Err(_) => {
                            uncheckable_roots.push(norm_root);
                            warned = true;
                        }
                    }
                }
                _ => {
                    uncheckable_roots.push(norm_root);
                    warned = true;
                }
            }
        }
        let warning = warned.then(|| {
            "One or more folder roots have custom or unreadable exclusions; candidates under those roots were skipped."
                .to_owned()
        });
        ExclusionState {
            rules: rules_out,
            uncheckable_roots,
            uncheckable_all,
            warning,
        }
    }

    fn is_excluded(path: &str, state: &ExclusionState) -> bool {
        if state.uncheckable_all
            || state
                .uncheckable_roots
                .iter()
                .any(|root| path_within_root(path, root))
        {
            return true;
        }
        let candidate = Path::new(path);
        state.rules.iter().any(|(root, rules)| {
            path_within_root(path, root)
                && path_matches_exclusions(Path::new(root), candidate, rules)
        })
    }

    pub fn search_content(
        &mut self,
        req: SearchContentRequest,
        cancel: &AtomicBool,
    ) -> Result<SearchContentResponse, ApiError> {
        if !self.policy.allow_content {
            return Err(ApiError::permission_denied(
                "Content search is disabled; pass --allow-content to enable.",
            ));
        }
        if req.needle.is_empty() || req.needle.len() > MAX_NEEDLE_BYTES {
            return Err(ApiError::invalid_argument(
                "needle must be 1 to 256 UTF-8 bytes.",
            ));
        }
        let max_files = self.policy.effective_content_candidates(req.max_files);
        let max_hits = self.policy.effective_content_hits(req.max_hits);
        let case_sensitive = req.case_sensitive.unwrap_or(false);
        let mut warnings = Vec::new();
        let mut truncated = false;

        let candidates: Vec<String> = match (req.paths, req.query) {
            (Some(paths), None) => {
                if paths.is_empty() {
                    return Err(ApiError::invalid_argument("paths must not be empty."));
                }
                if paths.len() > max_files {
                    return Err(ApiError::new(
                        ApiErrorCode::LimitExceeded,
                        format!("paths exceeds the maximum of {max_files} files per call."),
                    ));
                }
                paths
            }
            (None, Some(query)) => {
                // One more than needed, so that the loop below can tell that files are left.
                let (paths, unread, stale_warning) = self.search_raw_paths(query, max_files + 1)?;
                truncated = unread;
                if let Some(w) = stale_warning {
                    warnings.push(w);
                }
                paths
            }
            (Some(_), Some(_)) => {
                return Err(ApiError::invalid_argument(
                    "Specify either paths or query, not both.",
                ));
            }
            (None, None) => {
                return Err(ApiError::invalid_argument(
                    "Specify either paths or query for search_content.",
                ));
            }
        };

        let excl_state = self.load_exclusions_if_available();
        if let Some(w) = &excl_state.warning {
            warnings.push(w.clone());
        }

        let mut searched_files = 0usize;
        let mut skipped_files = 0usize;
        let mut skipped_excluded = 0usize;
        let mut bytes_read = 0u64;
        let mut hits = Vec::new();
        let mut seen = HashSet::new();
        let plain_cap = self
            .policy
            .max_plain_file_bytes
            .min(MAX_PLAIN_FILE_BYTES_CEILING);
        let doc_cap = self.policy.max_doc_file_bytes.min(MAX_DOC_FILE_BYTES);
        let total_cap = self.policy.max_content_total_bytes;

        for raw_path in candidates {
            if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                truncated = true;
                break;
            }
            let total_inspected = searched_files
                .saturating_add(skipped_files)
                .saturating_add(skipped_excluded);
            if total_inspected >= max_files || hits.len() >= max_hits || bytes_read >= total_cap {
                truncated = true;
                break;
            }
            let Ok(norm) = normalize_local_root(&raw_path) else {
                skipped_files += 1;
                continue;
            };
            if !seen.insert(fold_windows_path(&norm)) {
                continue;
            }
            if !self.path_permitted(&norm) {
                return Err(ApiError::permission_denied(
                    "Requested path is outside the allowed roots or is protected.",
                ));
            }
            if Self::is_excluded(&norm, &excl_state) {
                skipped_excluded += 1;
                continue;
            }
            let kind = classify_extension(&norm);
            let remaining_budget = total_cap.saturating_sub(bytes_read);
            let remaining_hits = max_hits.saturating_sub(hits.len());
            match kind {
                CandidateKind::Unsupported => {
                    skipped_files += 1;
                }
                CandidateKind::PlainText => {
                    let cap = plain_cap.min(remaining_budget);
                    let Ok((file, stamp)) = self.host.open_verified_file(Path::new(&norm), cap)
                    else {
                        skipped_files += 1;
                        continue;
                    };
                    if stamp.directory {
                        skipped_files += 1;
                        continue;
                    }
                    match search_plain_reader(
                        file,
                        &req.needle,
                        case_sensitive,
                        cap,
                        remaining_hits,
                        self.policy.max_snippet_chars,
                    ) {
                        Ok(outcome) => {
                            bytes_read = bytes_read.saturating_add(outcome.bytes_read);
                            if outcome.binary_skipped {
                                skipped_files += 1;
                                continue;
                            }
                            searched_files += 1;
                            truncated |= outcome.content_truncated || outcome.hit_limit_reached;
                            for (line, snippet) in outcome.hits {
                                hits.push(ContentHitEntry {
                                    path: escape_display(&norm),
                                    line,
                                    snippet,
                                    part_label: None,
                                    complete: !outcome.content_truncated,
                                    excerpt_truncated: outcome.content_truncated,
                                });
                            }
                        }
                        Err(_) => {
                            skipped_files += 1;
                        }
                    }
                }
                CandidateKind::Document => {
                    let cap = doc_cap.min(remaining_budget);
                    let Ok((file, stamp)) = self.host.open_verified_file(Path::new(&norm), cap)
                    else {
                        skipped_files += 1;
                        continue;
                    };
                    if stamp.directory {
                        skipped_files += 1;
                        continue;
                    }
                    let Ok(bytes) = read_bounded_bytes(file, cap) else {
                        skipped_files += 1;
                        continue;
                    };
                    bytes_read = bytes_read.saturating_add(bytes.len() as u64);
                    let ext = scope::extension_lower(&norm);
                    match self.host.extract_document(&ext, &bytes, cancel) {
                        Ok(doc) => {
                            searched_files += 1;
                            let (doc_hits, doc_trunc) = search_extracted_text(
                                &doc.text,
                                &req.needle,
                                case_sensitive,
                                remaining_hits,
                                self.policy.max_snippet_chars,
                            );
                            truncated |= doc_trunc;
                            for (line, snippet) in doc_hits {
                                hits.push(ContentHitEntry {
                                    path: escape_display(&norm),
                                    line,
                                    snippet,
                                    part_label: (!doc.part_label.is_empty())
                                        .then(|| escape_display(&doc.part_label)),
                                    complete: doc.complete,
                                    excerpt_truncated: doc.excerpt_truncated,
                                });
                            }
                        }
                        Err(_) => {
                            skipped_files += 1;
                        }
                    }
                }
            }
        }

        Ok(SearchContentResponse {
            needle: req.needle,
            searched_files,
            skipped_files,
            skipped_excluded,
            bytes_read,
            truncated,
            warnings,
            hits,
        })
    }

    pub fn inspect_archive(
        &mut self,
        req: InspectArchiveRequest,
        cancel: &AtomicBool,
    ) -> Result<InspectArchiveResponse, ApiError> {
        if !self.policy.allow_archives {
            return Err(ApiError::permission_denied(
                "Archive inspection is disabled; pass --allow-archives to enable.",
            ));
        }
        let norm = normalize_local_root(&req.path).map_err(ApiError::invalid_argument)?;
        if !self.path_permitted(&norm) {
            return Err(ApiError::permission_denied(
                "Requested archive is outside the allowed roots or is protected.",
            ));
        }
        let ext = scope::extension_lower(&norm);
        let read_only = match ext.as_str() {
            "zip" => false,
            "jar" => true,
            _ => {
                return Err(ApiError::invalid_argument(
                    "Only single-disk .zip and .jar archives are supported.",
                ));
            }
        };
        let listing = self
            .host
            .inspect_archive(Path::new(&norm), read_only, cancel)?;
        let filter = req.name_filter.as_deref().map(str::to_lowercase);
        let offset = req.offset.unwrap_or(0);
        let limit = self.policy.effective_archive_limit(req.limit);
        let filtered: Vec<ArchiveMemberInfo> = listing
            .members
            .into_iter()
            .filter(|m| {
                filter
                    .as_deref()
                    .is_none_or(|f| m.name.to_lowercase().contains(f))
            })
            .map(|mut m| {
                m.name = escape_display(&m.name);
                m.unsupported_reason = m.unsupported_reason.as_deref().map(escape_display);
                m
            })
            .collect();
        let total = filtered.len();
        let members: Vec<ArchiveMemberInfo> =
            filtered.into_iter().skip(offset).take(limit).collect();
        let truncated = offset.saturating_add(members.len()) < total;
        Ok(InspectArchiveResponse {
            path: escape_display(&norm),
            read_only: listing.read_only,
            entry_count: listing.entry_count,
            complete: listing.complete,
            warnings: listing.warnings.iter().map(|w| escape_display(w)).collect(),
            truncated,
            members,
        })
    }

    pub fn list_tags(&mut self) -> Result<ListTagsResponse, ApiError> {
        if !self.policy.allow_tags {
            return Err(ApiError::permission_denied(
                "Tag access is disabled; pass --allow-tags to enable.",
            ));
        }
        let catalog = self.host.read_tags()?;
        let mut counts: HashMap<u64, usize> = HashMap::new();
        for b in &catalog.bindings {
            if self.path_permitted(&b.path) {
                for &tid in &b.tag_ids {
                    *counts.entry(tid).or_insert(0) += 1;
                }
            }
        }
        let tags = catalog
            .tags
            .into_iter()
            .map(|t| TagInfo {
                id: t.id,
                name: escape_display(&t.name),
                color: t
                    .color
                    .map(|c| format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b)),
                binding_count: counts.get(&t.id).copied().unwrap_or(0),
            })
            .collect();
        Ok(ListTagsResponse { tags })
    }

    pub fn search_by_tag(
        &mut self,
        req: SearchByTagRequest,
    ) -> Result<SearchByTagResponse, ApiError> {
        if !self.policy.allow_tags {
            return Err(ApiError::permission_denied(
                "Tag access is disabled; pass --allow-tags to enable.",
            ));
        }
        let target = req.tag.trim();
        if target.is_empty() {
            return Err(ApiError::invalid_argument("tag name must not be empty."));
        }
        let limit = req
            .limit
            .unwrap_or(DEFAULT_SEARCH_LIMIT)
            .clamp(1, MAX_TAG_RESULT_LIMIT);
        let offset = req.offset.unwrap_or(0);
        let catalog = self.host.read_tags()?;
        let target_low = target.to_lowercase();
        let Some(tag) = catalog
            .tags
            .iter()
            .find(|t| t.name.to_lowercase() == target_low)
        else {
            return Ok(SearchByTagResponse {
                tag: escape_display(target),
                total_matched: 0,
                next_offset: None,
                items: Vec::new(),
            });
        };
        let mut matched: Vec<(String, TaggedPathEntry)> = catalog
            .bindings
            .iter()
            .filter(|b| b.tag_ids.contains(&tag.id) && self.path_permitted(&b.path))
            .map(|b| {
                (
                    fold_windows_path(&b.path),
                    TaggedPathEntry {
                        path: escape_display(&b.path),
                        display_name: escape_display(
                            Path::new(&b.path)
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or(&b.path),
                        ),
                        size_bytes: b.stamp.size,
                        directory: b.stamp.directory,
                    },
                )
            })
            .collect();
        matched.sort_by(|(a, _), (b, _)| a.cmp(b));
        let total_matched = matched.len();
        let items: Vec<TaggedPathEntry> = matched
            .into_iter()
            .skip(offset)
            .take(limit)
            .map(|(_, entry)| entry)
            .collect();
        let next_offset = (offset.saturating_add(items.len()) < total_matched)
            .then_some(offset.saturating_add(items.len()));
        Ok(SearchByTagResponse {
            tag: escape_display(&tag.name),
            total_matched,
            next_offset,
            items,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ffinder_core_model::{ItemId, SnapshotGeneration};
    use ffinder_ipc::VolumeStatus;
    use ffinder_user_profile::tags::TagAction;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[derive(Default)]
    struct MockIndex {
        requests: Rc<RefCell<Vec<IpcRequest>>>,
        rows: Vec<SearchResultRow>,
        roots: Vec<FolderRootStatus>,
        exclusions: Vec<(String, String, Vec<String>)>,
        error_exclusion_ids: Vec<String>,
        offline: bool,
    }

    impl IndexClient for MockIndex {
        fn send(&mut self, request: IpcRequest) -> Result<IpcResponse, ApiError> {
            self.requests.borrow_mut().push(request.clone());
            if self.offline {
                return Err(ApiError::service_unavailable("offline"));
            }
            match request {
                IpcRequest::Negotiate { .. } => Ok(IpcResponse::Negotiated {
                    version: CURRENT_PROTOCOL_VERSION,
                }),
                IpcRequest::Status => Ok(IpcResponse::Status(StatusResponse {
                    health: ServiceHealth::Ready,
                    generation: Some(SnapshotGeneration::new(7)),
                    volumes: vec!["C:\\".into()],
                    volume_statuses: vec![VolumeStatus {
                        root: "C:\\".into(),
                        freshness: VolumeFreshness::Fresh,
                        dirty_reason: None,
                    }],
                    client_sid: "S-1-5-21-SECRET".into(),
                })),
                IpcRequest::FolderRoots => Ok(IpcResponse::FolderRoots {
                    roots: self
                        .exclusions
                        .iter()
                        .map(|(id, path, _)| FolderRootStatus::fresh(id.clone(), path.clone()))
                        .chain(self.roots.clone())
                        .collect(),
                }),
                IpcRequest::FolderExclusions {
                    id,
                    exclusions: None,
                } => {
                    if self.error_exclusion_ids.contains(&id) {
                        return Ok(IpcResponse::Error {
                            code: ffinder_ipc::IpcErrorCode::InvalidQuery,
                            message: "custom rules cannot be edited".into(),
                        });
                    }
                    let rules = self
                        .exclusions
                        .iter()
                        .find(|(rid, _, _)| rid == &id)
                        .map(|(_, _, r)| r.clone())
                        .unwrap_or_default();
                    Ok(IpcResponse::FolderExclusions {
                        id,
                        exclusions: rules,
                    })
                }
                IpcRequest::Search(sr) => {
                    let slice: Vec<_> = self
                        .rows
                        .iter()
                        .skip(sr.page.offset)
                        .take(sr.page.limit)
                        .cloned()
                        .collect();
                    let next = (sr.page.offset + slice.len() < self.rows.len())
                        .then_some(sr.page.offset + slice.len());
                    Ok(IpcResponse::Search {
                        generation: SnapshotGeneration::new(7),
                        rows: slice,
                        next_offset: next,
                        corrected: None,
                    })
                }
                _ => Err(ApiError::permission_denied("unexpected mutating request")),
            }
        }
    }

    struct MockHost {
        files: HashMap<String, Vec<u8>>,
        tags: TagCatalog,
        private_prefix: String,
    }

    impl LocalToolHost for MockHost {
        fn open_verified_file(
            &self,
            path: &Path,
            max_bytes: u64,
        ) -> Result<(File, FileStamp), ApiError> {
            let key = fold_windows_path(&path.to_string_lossy());
            let bytes = self
                .files
                .get(&key)
                .ok_or_else(|| ApiError::not_found("missing"))?;
            if bytes.len() as u64 > max_bytes {
                return Err(ApiError::new(ApiErrorCode::LimitExceeded, "too large"));
            }
            static TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let seq = TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let tmp_path = std::env::temp_dir()
                .join(format!("ffinder-api-mock-{}-{seq}.tmp", std::process::id(),));
            std::fs::write(&tmp_path, bytes).map_err(|_| ApiError::internal("tmp write"))?;
            let f = File::open(&tmp_path).map_err(|_| ApiError::internal("tmp open"))?;
            let _ = std::fs::remove_file(&tmp_path);
            Ok((
                f,
                FileStamp {
                    volume: 1,
                    id: [1; 16],
                    created: 1,
                    modified: 1,
                    size: bytes.len() as u64,
                    directory: false,
                },
            ))
        }

        fn extract_document(
            &self,
            _ext: &str,
            bytes: &[u8],
            _cancel: &AtomicBool,
        ) -> Result<ExtractedDocument, ApiError> {
            Ok(ExtractedDocument {
                text: String::from_utf8_lossy(bytes).into_owned(),
                part_label: "page 1".into(),
                complete: true,
                excerpt_truncated: false,
                status_note: None,
            })
        }

        fn inspect_archive(
            &self,
            _path: &Path,
            read_only: bool,
            _cancel: &AtomicBool,
        ) -> Result<ArchiveListingInfo, ApiError> {
            Ok(ArchiveListingInfo {
                read_only,
                entry_count: 2,
                members: vec![
                    ArchiveMemberInfo {
                        ordinal: 0,
                        name: "dir/\u{202E}evil.txt".into(),
                        compressed_size: 10,
                        uncompressed_size: 20,
                        crc32: 1,
                        method: 8,
                        is_dir: false,
                        is_symlink_or_special: false,
                        unsupported_reason: None,
                    },
                    ArchiveMemberInfo {
                        ordinal: 1,
                        name: "readme.md".into(),
                        compressed_size: 5,
                        uncompressed_size: 5,
                        crc32: 2,
                        method: 0,
                        is_dir: false,
                        is_symlink_or_special: false,
                        unsupported_reason: None,
                    },
                ],
                warnings: vec![],
                complete: true,
            })
        }

        fn read_tags(&self) -> Result<TagCatalog, ApiError> {
            Ok(self.tags.clone())
        }

        fn is_private_data(&self, path: &Path) -> bool {
            let p = fold_windows_path(&path.to_string_lossy());
            p.starts_with(&self.private_prefix)
        }
    }

    /// A row as the service sends it, with `/`.
    fn row(id: u64, path: &str) -> SearchResultRow {
        SearchResultRow::new(ItemId::new(id), path.replace('\\', "/")).with_metadata(
            ItemKind::File,
            12,
            20261230,
        )
    }

    #[test]
    fn root_scope_enforces_path_boundaries_and_blocks_or_injection() {
        assert_eq!(normalize_local_root(r"c:\Proj\").unwrap(), r"C:\Proj");
        assert!(normalize_local_root(r"\\server\share\a").is_err());
        assert!(normalize_local_root(r"C:\Proj\..\Secret").is_err());
        assert!(normalize_local_root(r"C:\Proj\file.txt:stream").is_err());
        assert_eq!(normalize_local_root("C:/Proj/a").unwrap(), r"C:\Proj\a");
        assert!(normalize_local_root("//server/share/a").is_err());
        assert!(normalize_local_root("C:/Proj/../Secret").is_err());
        assert!(path_within_root(r"C:\Proj\a.txt", r"C:\Proj"));
        assert!(!path_within_root(r"C:\Projects\a.txt", r"C:\Proj"));
        assert!(path_within_root(r"C:\anything.txt", r"C:\"));

        let reqs = Rc::new(RefCell::new(Vec::new()));
        let idx = MockIndex {
            requests: Rc::clone(&reqs),
            rows: vec![
                row(1, r"C:\Proj\ok.rs"),
                row(2, r"C:\Projects\escape.rs"),
                row(3, r"C:\Users\Demo\AppData\Local\FFinder\secret.db"),
                row(4, r"C:\Secret\other.txt"),
            ],
            ..Default::default()
        };
        let host = MockHost {
            files: HashMap::new(),
            tags: TagCatalog::default(),
            private_prefix: r"C:\USERS\DEMO\APPDATA\LOCAL\FFINDER".into(),
        };
        let policy = ApiPolicy {
            allowed_roots: vec![r"C:\Proj".into()],
            ..Default::default()
        };
        let mut api = ReadOnlyApi::new(idx, host, policy);
        let resp = api
            .search_files(SearchFilesRequest {
                query: "ok OR escape OR other".into(),
                limit: Some(50),
                offset: None,
                sort: None,
                descending: None,
            })
            .unwrap();
        assert_eq!(resp.items.len(), 1);
        assert_eq!(resp.items[0].path, r"C:\Proj\ok.rs");
        assert_eq!(resp.items[0].display_name, "ok.rs");
        assert!(reqs.borrow().iter().any(|r| matches!(
            r, IpcRequest::Search(s) if s.query == r#"ok OR escape OR other within:"C:\Proj""#
        )));
    }

    #[test]
    fn a_relative_folder_is_refused_with_a_reason() {
        let host = MockHost {
            files: HashMap::new(),
            tags: TagCatalog::default(),
            private_prefix: r"C:\PRIVATE".into(),
        };
        let policy = ApiPolicy {
            allowed_roots: vec![r"C:\W".into()],
            allow_content: true,
            ..Default::default()
        };
        let mut api = ReadOnlyApi::new(MockIndex::default(), host, policy);
        let error = api
            .search_files(SearchFilesRequest {
                query: "Cargo.toml within:crates".into(),
                limit: None,
                offset: None,
                sort: None,
                descending: None,
            })
            .unwrap_err();
        assert_eq!(error.code, ApiErrorCode::InvalidArgument);
        assert!(error.message.contains("full folder path"), "{error:?}");
    }

    #[test]
    fn searches_warn_while_a_folder_in_scope_is_not_fully_scanned() {
        const ONLINE: &str = "watcher reported root online; reconciliation required | scanning";
        const PARTIAL: &str = "partial coverage: some entries were inaccessible";
        const WARNING: &str = r"scan not finished for C:\; matches there can be missing";
        for (c, d, expected) in [
            (ONLINE, PARTIAL, Some(WARNING)),
            // A drive that is never readable in full must not warn for good.
            (PARTIAL, PARTIAL, None),
            // Folders outside the root do not matter and are not named.
            (PARTIAL, ONLINE, None),
        ] {
            let idx = MockIndex {
                roots: vec![
                    FolderRootStatus::stale("c", r"C:\", c),
                    FolderRootStatus::stale("d", r"D:\", d),
                ],
                ..Default::default()
            };
            let host = MockHost {
                files: HashMap::new(),
                tags: TagCatalog::default(),
                private_prefix: r"C:\PRIVATE".into(),
            };
            let policy = ApiPolicy {
                allowed_roots: vec![r"C:\W".into()],
                allow_content: true,
                ..Default::default()
            };
            let mut api = ReadOnlyApi::new(idx, host, policy);
            let files = api
                .search_files(SearchFilesRequest {
                    query: "plan".into(),
                    limit: None,
                    offset: None,
                    sort: None,
                    descending: None,
                })
                .unwrap();
            assert!(files.items.is_empty());
            assert_eq!(files.stale_warning.as_deref(), expected);
            let content = api
                .search_content(
                    SearchContentRequest {
                        needle: "token".into(),
                        case_sensitive: None,
                        paths: None,
                        query: Some("plan".into()),
                        max_files: None,
                        max_hits: None,
                    },
                    &AtomicBool::new(false),
                )
                .unwrap();
            assert_eq!(content.warnings.first().map(String::as_str), expected);
        }
    }

    #[test]
    fn both_file_dates_are_local_days() {
        // Noon in UTC is the same day in nearly every time zone.
        let times = ffinder_query_engine::FileTimes {
            modified: 0,
            created: 1_797_854_400,
        };
        let entry = ReadOnlyApi::<MockIndex, MockHost>::row_to_entry(
            &row(1, r"C:\W\a.txt").with_times(times),
        );
        assert_eq!(entry.modified_yyyymmdd, Some(20261230));
        assert_eq!(entry.created_yyyymmdd, Some(20261221));
        let unknown = ReadOnlyApi::<MockIndex, MockHost>::row_to_entry(&row(1, r"C:\W\a.txt"));
        assert_eq!(unknown.created_yyyymmdd, None);
    }

    #[test]
    fn content_search_by_query_says_when_files_are_left() {
        let host = MockHost {
            files: [r"C:\W\a.txt", r"C:\W\b.txt"]
                .map(|p| (fold_windows_path(p), b"token".to_vec()))
                .into(),
            tags: TagCatalog::default(),
            private_prefix: r"C:\PRIVATE".into(),
        };
        let idx = MockIndex {
            rows: vec![row(1, r"C:\W\a.txt"), row(2, r"C:\W\b.txt")],
            ..Default::default()
        };
        let policy = ApiPolicy {
            allow_content: true,
            ..Default::default()
        };
        let mut api = ReadOnlyApi::new(idx, host, policy);
        let mut search = |query: &str, max_files| {
            api.search_content(
                SearchContentRequest {
                    needle: "token".into(),
                    case_sensitive: None,
                    paths: None,
                    query: Some(query.into()),
                    max_files: Some(max_files),
                    max_hits: None,
                },
                &AtomicBool::new(false),
            )
        };
        for (max_files, truncated) in [(1, true), (2, false)] {
            let found = search("txt", max_files).unwrap();
            assert_eq!((found.hits.len(), found.truncated), (max_files, truncated));
        }
        // Without a root, an empty query would mean every file.
        let empty = search(" ", 2).unwrap_err();
        assert_eq!(empty.code, ApiErrorCode::InvalidArgument);
    }

    #[test]
    fn disabled_opt_in_tools_fail_closed() {
        let idx = MockIndex::default();
        let host = MockHost {
            files: HashMap::new(),
            tags: TagCatalog::default(),
            private_prefix: r"C:\PRIVATE".into(),
        };
        let mut api = ReadOnlyApi::new(idx, host, ApiPolicy::default());
        let cancel = AtomicBool::new(false);
        assert_eq!(
            api.search_content(
                SearchContentRequest {
                    needle: "hello".into(),
                    case_sensitive: None,
                    paths: Some(vec![r"C:\Proj\a.txt".into()]),
                    query: None,
                    max_files: None,
                    max_hits: None,
                },
                &cancel,
            )
            .unwrap_err()
            .code,
            ApiErrorCode::PermissionDenied
        );
        assert_eq!(
            api.inspect_archive(
                InspectArchiveRequest {
                    path: r"C:\Proj\a.zip".into(),
                    name_filter: None,
                    offset: None,
                    limit: None,
                },
                &cancel,
            )
            .unwrap_err()
            .code,
            ApiErrorCode::PermissionDenied
        );
        assert_eq!(
            api.list_tags().unwrap_err().code,
            ApiErrorCode::PermissionDenied
        );
        assert_eq!(
            api.search_by_tag(SearchByTagRequest {
                tag: "work".into(),
                limit: None,
                offset: None,
            })
            .unwrap_err()
            .code,
            ApiErrorCode::PermissionDenied
        );
    }

    #[test]
    fn search_files_never_sends_preferred_and_rejects_content_or_unpermitted_tag() {
        let reqs = Rc::new(RefCell::new(Vec::new()));
        let idx = MockIndex {
            requests: Rc::clone(&reqs),
            rows: vec![row(1, r"C:\Work\note.txt")],
            ..Default::default()
        };
        let host = MockHost {
            files: HashMap::new(),
            tags: TagCatalog::default(),
            private_prefix: r"C:\PRIVATE".into(),
        };
        let mut api = ReadOnlyApi::new(idx, host, ApiPolicy::default());
        let _ = api
            .search_files(SearchFilesRequest {
                query: "note".into(),
                limit: Some(10),
                offset: Some(0),
                sort: Some(ApiSortField::Relevance),
                descending: Some(false),
            })
            .unwrap();
        {
            let seen = reqs.borrow();
            let sent_search = seen.iter().find_map(|r| match r {
                IpcRequest::Search(s) => Some(s),
                _ => None,
            });
            assert!(sent_search.unwrap().preferred.is_empty());
        }

        assert_eq!(
            api.search_files(SearchFilesRequest {
                query: r#"content:"secret""#.into(),
                limit: None,
                offset: None,
                sort: None,
                descending: None,
            })
            .unwrap_err()
            .code,
            ApiErrorCode::InvalidArgument
        );
        assert_eq!(
            api.search_files(SearchFilesRequest {
                query: "tag:Work".into(),
                limit: None,
                offset: None,
                sort: None,
                descending: None,
            })
            .unwrap_err()
            .code,
            ApiErrorCode::PermissionDenied
        );
        // Ensure index_status omits internal SID.
        let status_json = serde_json::to_string(&api.index_status().unwrap()).unwrap();
        assert!(!status_json.contains("S-1-5-21-SECRET"));
    }

    #[test]
    fn search_content_respects_exclusions_caps_and_escapes_bidi() {
        let mut files = HashMap::new();
        files.insert(
            fold_windows_path(r"C:\Proj\keep.txt"),
            "alpha \u{202E}secret token line\nsecond line"
                .as_bytes()
                .to_vec(),
        );
        files.insert(
            fold_windows_path(r"C:\Proj\build\skip.txt"),
            b"secret token inside excluded dir".to_vec(),
        );
        let idx = MockIndex {
            exclusions: vec![("r1".into(), r"C:\Proj".into(), vec!["build".into()])],
            ..Default::default()
        };
        let host = MockHost {
            files,
            tags: TagCatalog::default(),
            private_prefix: r"C:\PRIVATE".into(),
        };
        let policy = ApiPolicy {
            allowed_roots: vec![r"C:\Proj".into()],
            allow_content: true,
            ..Default::default()
        };
        let mut api = ReadOnlyApi::new(idx, host, policy);
        let resp = api
            .search_content(
                SearchContentRequest {
                    needle: "secret token".into(),
                    case_sensitive: Some(false),
                    paths: Some(vec![
                        r"C:\Proj\keep.txt".into(),
                        r"C:\Proj\build\skip.txt".into(),
                    ]),
                    query: None,
                    max_files: Some(10),
                    max_hits: Some(10),
                },
                &AtomicBool::new(false),
            )
            .unwrap();
        assert_eq!(resp.searched_files, 1);
        assert_eq!(resp.skipped_excluded, 1);
        assert_eq!(resp.hits.len(), 1);
        assert!(resp.hits[0].snippet.contains(r"\u{202E}"));
        assert!(!resp.hits[0].snippet.contains('\u{202E}'));

        // Out-of-root direct path is denied.
        assert_eq!(
            api.search_content(
                SearchContentRequest {
                    needle: "x".into(),
                    case_sensitive: None,
                    paths: Some(vec![r"C:\Other\nope.txt".into()]),
                    query: None,
                    max_files: None,
                    max_hits: None,
                },
                &AtomicBool::new(false),
            )
            .unwrap_err()
            .code,
            ApiErrorCode::PermissionDenied
        );
    }

    #[test]
    fn inspect_archive_and_tags_enforce_root_scope_and_opt_in() {
        let cat = TagCatalog::default();
        let create = cat.edit(TagAction::CreateTag {
            name: "Client".into(),
            color: None,
        });
        let cat = cat.apply(create, 1).unwrap();
        let tid = cat.tags[0].id;
        let stamp = FileStamp {
            volume: 1,
            id: [9; 16],
            created: 1,
            modified: 1,
            size: 10,
            directory: false,
        };
        let a1 = cat.edit(TagAction::Assign {
            path: r"C:\Proj\in.txt".into(),
            stamp,
            tag_id: tid,
        });
        let cat = cat.apply(a1, 2).unwrap();
        let a2 = cat.edit(TagAction::Assign {
            path: r"C:\Outside\out.txt".into(),
            stamp: FileStamp {
                id: [8; 16],
                ..stamp
            },
            tag_id: tid,
        });
        let cat = cat.apply(a2, 3).unwrap();

        let host = MockHost {
            files: HashMap::new(),
            tags: cat,
            private_prefix: r"C:\PRIVATE".into(),
        };
        let policy = ApiPolicy {
            allowed_roots: vec![r"C:\Proj".into()],
            allow_archives: true,
            allow_tags: true,
            ..Default::default()
        };
        let mut api = ReadOnlyApi::new(MockIndex::default(), host, policy);
        let tags = api.list_tags().unwrap();
        assert_eq!(tags.tags.len(), 1);
        assert_eq!(tags.tags[0].binding_count, 1);

        let by_tag = api
            .search_by_tag(SearchByTagRequest {
                tag: "client".into(),
                limit: None,
                offset: None,
            })
            .unwrap();
        assert_eq!(by_tag.total_matched, 1);
        assert_eq!(by_tag.items[0].path, r"C:\Proj\in.txt");

        let arch = api
            .inspect_archive(
                InspectArchiveRequest {
                    path: r"C:\Proj\pack.zip".into(),
                    name_filter: None,
                    offset: None,
                    limit: None,
                },
                &AtomicBool::new(false),
            )
            .unwrap();
        assert_eq!(arch.members.len(), 2);
        assert!(arch.members[0].name.contains(r"\u{202E}"));
        assert_eq!(
            api.inspect_archive(
                InspectArchiveRequest {
                    path: r"C:\Outside\pack.zip".into(),
                    name_filter: None,
                    offset: None,
                    limit: None,
                },
                &AtomicBool::new(false),
            )
            .unwrap_err()
            .code,
            ApiErrorCode::PermissionDenied
        );
    }

    #[test]
    fn review_regressions_exclusions_binary_budget_pagination_and_bidi_snippet() {
        // H1: errored/custom FolderExclusions fails closed and skips candidates under that root.
        let mut files = HashMap::new();
        files.insert(
            fold_windows_path(r"C:\Custom\secret.txt"),
            b"token".to_vec(),
        );
        files.insert(fold_windows_path(r"C:\Clean\ok.txt"), b"token".to_vec());
        let idx = MockIndex {
            exclusions: vec![
                ("r1".into(), r"C:\Custom".into(), vec![]),
                ("r2".into(), r"C:\Clean".into(), vec![]),
            ],
            error_exclusion_ids: vec!["r1".into()],
            ..Default::default()
        };
        let host = MockHost {
            files,
            tags: TagCatalog::default(),
            private_prefix: r"C:\PRIVATE".into(),
        };
        let policy = ApiPolicy {
            allow_content: true,
            ..Default::default()
        };
        let mut api = ReadOnlyApi::new(idx, host, policy);
        let resp = api
            .search_content(
                SearchContentRequest {
                    needle: "token".into(),
                    case_sensitive: None,
                    paths: Some(vec![
                        r"C:\Custom\secret.txt".into(),
                        r"C:\Clean\ok.txt".into(),
                    ]),
                    query: None,
                    max_files: Some(10),
                    max_hits: Some(10),
                },
                &AtomicBool::new(false),
            )
            .unwrap();
        assert_eq!(resp.skipped_excluded, 1);
        assert_eq!(resp.searched_files, 1);
        assert_eq!(resp.hits.len(), 1);
        assert_eq!(resp.hits[0].path, r"C:\Clean\ok.txt");
        assert!(!resp.warnings.is_empty());

        // M1: binary \0 plain-text file counts toward total byte budget and is not double-counted.
        let mut bfiles = HashMap::new();
        bfiles.insert(fold_windows_path(r"C:\Clean\bin.txt"), vec![0u8; 64]);
        bfiles.insert(fold_windows_path(r"C:\Clean\after.txt"), b"token".to_vec());
        let host2 = MockHost {
            files: bfiles,
            tags: TagCatalog::default(),
            private_prefix: r"C:\PRIVATE".into(),
        };
        let policy2 = ApiPolicy {
            allow_content: true,
            max_content_total_bytes: 64,
            ..Default::default()
        };
        let mut api2 = ReadOnlyApi::new(MockIndex::default(), host2, policy2);
        let bresp = api2
            .search_content(
                SearchContentRequest {
                    needle: "token".into(),
                    case_sensitive: None,
                    paths: Some(vec![
                        r"C:\Clean\bin.txt".into(),
                        r"C:\Clean\after.txt".into(),
                    ]),
                    query: None,
                    max_files: None,
                    max_hits: None,
                },
                &AtomicBool::new(false),
            )
            .unwrap();
        assert_eq!(bresp.bytes_read, 64);
        assert_eq!(bresp.searched_files, 0);
        assert_eq!(bresp.skipped_files, 1);
        assert!(bresp.truncated);

        // M4: unscoped private-data row does not stall pagination.
        let p_idx = MockIndex {
            rows: vec![
                row(1, r"C:\PRIVATE\secret.db"),
                row(2, r"C:\Work\one.txt"),
                row(3, r"C:\Work\two.txt"),
            ],
            ..Default::default()
        };
        let p_host = MockHost {
            files: HashMap::new(),
            tags: TagCatalog::default(),
            private_prefix: r"C:\PRIVATE".into(),
        };
        let mut p_api = ReadOnlyApi::new(p_idx, p_host, ApiPolicy::default());
        let page1 = p_api
            .search_files(SearchFilesRequest {
                query: "txt".into(),
                limit: Some(1),
                offset: Some(0),
                sort: None,
                descending: None,
            })
            .unwrap();
        assert_eq!(page1.items.len(), 1);
        assert_eq!(page1.items[0].path, r"C:\Work\one.txt");
        assert_eq!(page1.next_offset, Some(1));
        assert!(!page1.truncated);
        let page2 = p_api
            .search_files(SearchFilesRequest {
                query: "txt".into(),
                limit: Some(1),
                offset: Some(1),
                sort: None,
                descending: None,
            })
            .unwrap();
        assert_eq!(page2.items.len(), 1);
        assert_eq!(page2.items[0].path, r"C:\Work\two.txt");
        assert_eq!(page2.next_offset, None);

        // L1: long line with BiDi prefix keeps snippet centered on match.
        let line = format!(
            "{}{} NEEDLE_HERE {}",
            "\u{202E}".repeat(40),
            "a".repeat(200),
            "z".repeat(200)
        );
        let scan =
            content::search_plain_reader(line.as_bytes(), "needle_here", false, 4096, 10, 80)
                .unwrap();
        assert_eq!(scan.hits.len(), 1);
        assert!(scan.hits[0].1.contains("NEEDLE_HERE"));
    }
}
