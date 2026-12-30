//! Client-side local query guard and complete IPC 9 candidate enumeration.
//! Enforces both paging contracts (`Search` <= 1,000 rows and `FilePage` with
//! `FILE_PAGE_SIZE`), server process continuity, 64 KiB request limits,
//! correction consent with original-query replay, and raw row/byte caps.

use crate::{GuiIpcClient, GuiServiceError, SortDirection};
use ffinder_core_model::SnapshotGeneration;
use ffinder_ipc::{
    FILE_PAGE_SIZE, FolderRootFreshness, FolderRootStatus, IpcEnvelope, IpcRequest, IpcResponse,
    MAX_PREFERRED_PATHS, MAX_REQUEST_BYTES, PageSpec, SearchRequest, ServerIdentity,
};
use ffinder_query_engine::{
    ClientQuerySplit, LocalQuery, SearchResultRow, SortField, SortOrder, rewrite_relative_dates,
    scan_client_tokens, split_client_query,
};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

pub(super) const MAX_RAW_CANDIDATES: usize = 100_000;
pub(super) const MAX_RETAINED_BYTES: usize = 64 * 1024 * 1024;
pub(super) const MAX_SEARCH_PAGE_ROWS: usize = 1_000;

static NEXT_JOB_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct CandidateFreeze {
    /// Original expression as typed by the user (never sent raw if local).
    pub original_query: String,
    /// Metadata-only query with relative dates rewritten to absolute endpoints.
    pub metadata_query: String,
    pub sort: Option<(SortField, SortDirection)>,
    pub preferred: Vec<String>,
    pub preferred_trimmed: bool,
    pub accept_corrected: Option<String>,
    pub root_statuses: Vec<FolderRootStatus>,
    pub window_id: u64,
    pub job_id: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum CandidateError {
    Invalid(String),
    Cancelled,
    Inconsistent(String),
    Service(String),
    RequestTooLarge(String),
}

impl CandidateError {
    pub(super) fn user_message(&self) -> String {
        match self {
            Self::Invalid(msg)
            | Self::Inconsistent(msg)
            | Self::Service(msg)
            | Self::RequestTooLarge(msg) => msg.clone(),
            Self::Cancelled => "Search cancelled.".into(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct CandidateReport {
    pub rows: Vec<SearchResultRow>,
    pub generation: Option<SnapshotGeneration>,
    pub server_id: Option<ServerIdentity>,
    pub corrected: Option<String>,
    pub needs_correction_consent: bool,
    pub partial: bool,
    pub uncertain_continuity: bool,
    pub coverage_warnings: Vec<String>,
    pub preferred_trimmed: bool,
    pub raw_rows_seen: usize,
}

impl CandidateReport {
    pub fn can_authorize_whole_query_write(&self) -> bool {
        !self.partial
            && !self.uncertain_continuity
            && !self.needs_correction_consent
            && self.coverage_warnings.is_empty()
    }
}

/// Returns `true` when `query` uses or attempts to use `tag:` or `content:`
/// (valid, incomplete, or diagnostic). Never returns `true` for quoted literals
/// or metadata values such as `path:"folder tag:x"`.
pub(super) fn query_has_local_clause(query: &str) -> bool {
    !matches!(split_client_query(query), ClientQuerySplit::Ordinary)
}

/// Returns `Some(local)` only when `query` is a valid local query containing
/// at least one `tag:` or `content:` clause.
#[allow(dead_code)]
pub(super) fn parse_local_query(query: &str) -> Option<LocalQuery> {
    match split_client_query(query) {
        ClientQuerySplit::Local(local) => Some(local),
        _ => None,
    }
}

/// Builds a frozen request snapshot from `metadata_query`, rewriting relative
/// dates to inclusive ranges for `today` and trimming `preferred` once before
/// starting if the encoded IPC envelope would exceed 64 KiB.
#[allow(clippy::too_many_arguments)]
pub(super) fn freeze_request(
    original_query: &str,
    metadata_query: &str,
    sort: Option<(SortField, SortDirection)>,
    mut preferred: Vec<String>,
    accept_corrected: Option<String>,
    root_statuses: Vec<FolderRootStatus>,
    window_id: u64,
    today: chrono::NaiveDate,
) -> Result<CandidateFreeze, CandidateError> {
    let rewritten = rewrite_relative_dates(metadata_query, today)
        .map_err(|_| CandidateError::Invalid("Check the search filter syntax.".into()))?;
    let mut preferred_trimmed = false;
    if preferred.len() > MAX_PREFERRED_PATHS {
        preferred.truncate(MAX_PREFERRED_PATHS);
        preferred_trimmed = true;
    }
    let job_id = NEXT_JOB_ID.fetch_add(1, Ordering::Relaxed);
    let make_req = |pref: &[String]| {
        let sort_order = sort
            .or_else(|| {
                (!rewritten.trim().is_empty())
                    .then_some((SortField::Relevance, SortDirection::Ascending))
            })
            .map(|(field, direction)| SortOrder {
                field,
                descending: direction == SortDirection::Descending,
            });
        IpcRequest::Search(SearchRequest {
            query: rewritten.clone(),
            page: PageSpec {
                offset: 0,
                limit: if rewritten.trim().is_empty() {
                    FILE_PAGE_SIZE
                } else {
                    MAX_SEARCH_PAGE_ROWS
                },
            },
            cancellation_id: Some(format!(
                "cand-{}-{window_id}-{job_id}-0",
                std::process::id()
            )),
            sort: sort_order,
            preferred: pref.to_vec(),
        })
    };
    let fits = |pref: &[String]| {
        let env = IpcEnvelope::request(
            ffinder_ipc::RequestId::new(1),
            ffinder_ipc::ClientIdentity::local_user("GUI"),
            make_req(pref),
        );
        env.encode().len() <= MAX_REQUEST_BYTES
    };
    while !fits(&preferred) && !preferred.is_empty() {
        preferred.pop();
        preferred_trimmed = true;
    }
    if !fits(&preferred) {
        return Err(CandidateError::RequestTooLarge(
            "The search request exceeds the 64 KiB IPC limit. Shorten the query.".into(),
        ));
    }
    Ok(CandidateFreeze {
        original_query: original_query.to_owned(),
        metadata_query: rewritten,
        sort,
        preferred,
        preferred_trimmed,
        accept_corrected,
        root_statuses,
        window_id,
        job_id,
    })
}

fn estimated_row_bytes(row: &SearchResultRow) -> usize {
    let mut size = row.path().len().saturating_add(64);
    if row.metadata().is_some() {
        size = size.saturating_add(32);
    }
    size
}

fn root_warnings(roots: &[FolderRootStatus]) -> Vec<String> {
    let mut warnings = Vec::new();
    for root in roots {
        if root.freshness == FolderRootFreshness::Offline {
            warnings.push(format!("Location is offline: {}", root.path));
        } else if root.freshness != FolderRootFreshness::Fresh
            || root
                .detail
                .as_deref()
                .is_some_and(|d| d.to_lowercase().contains("scanning"))
        {
            warnings.push(format!(
                "Location may be incomplete or stale: {}",
                root.path
            ));
        }
    }
    warnings
}

/// Collects all matching indexed rows using the strict IPC 9 paging contracts.
/// Stops cleanly on cancellation, inconsistent responses, generation/server
/// changes, or raw row/byte ceilings.
pub(super) fn collect_candidates(
    client: &mut (impl GuiIpcClient + ?Sized),
    freeze: &CandidateFreeze,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(usize),
) -> Result<CandidateReport, CandidateError> {
    let is_browse = freeze.metadata_query.trim().is_empty();
    let pid = std::process::id();
    let mut page_index = 0usize;
    let mut offset = 0usize;
    let mut expected_total: Option<usize> = None;
    let mut expected_gen: Option<SnapshotGeneration> = None;
    let mut expected_server: Option<ServerIdentity> = None;
    let mut uncertain_continuity = false;
    let mut agreed_corrected: Option<String> = None;
    let mut seen_paths = HashSet::<String>::new();
    let mut rows = Vec::new();
    let mut retained_bytes = 0usize;
    let mut raw_rows_seen = 0usize;
    let mut partial = false;
    let mut coverage_warnings = root_warnings(&freeze.root_statuses);
    let sort_order = freeze
        .sort
        .or_else(|| (!is_browse).then_some((SortField::Relevance, SortDirection::Ascending)))
        .map(|(field, direction)| SortOrder {
            field,
            descending: direction == SortDirection::Descending,
        });

    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(CandidateError::Cancelled);
        }
        let limit = if is_browse {
            FILE_PAGE_SIZE
        } else {
            MAX_SEARCH_PAGE_ROWS
        };
        let cancel_id = format!(
            "cand-{pid}-{}-{}-{page_index}",
            freeze.window_id, freeze.job_id
        );
        let req = IpcRequest::Search(SearchRequest {
            query: freeze.metadata_query.clone(),
            page: PageSpec { offset, limit },
            cancellation_id: Some(cancel_id.clone()),
            sort: sort_order,
            preferred: freeze.preferred.clone(),
        });
        let (resp, server_id) = match client.send_tracked(req) {
            Ok(pair) => pair,
            Err(GuiServiceError::ServiceUnavailable { message })
            | Err(GuiServiceError::Transport { message }) => {
                return Err(CandidateError::Service(message));
            }
            Err(GuiServiceError::TimedOut { .. }) => {
                return Err(CandidateError::Service("Search timed out.".into()));
            }
        };
        if cancel.load(Ordering::Relaxed) {
            return Err(CandidateError::Cancelled);
        }
        if page_index == 0 {
            expected_server = server_id;
            if server_id.is_none() {
                uncertain_continuity = true;
            }
        } else if expected_server != server_id {
            return Err(CandidateError::Inconsistent(
                "The background service restarted during collection. Retry the search.".into(),
            ));
        }

        if is_browse {
            let IpcResponse::FilePage {
                generation,
                rows: page_rows,
                total,
                scanning,
                preview,
            } = resp
            else {
                return Err(CandidateError::Inconsistent(
                    "Unexpected reply while paging files.".into(),
                ));
            };
            if preview {
                return Err(CandidateError::Inconsistent(
                    "File list is still building a preview. Try again when ready.".into(),
                ));
            }
            if scanning {
                coverage_warnings
                    .push("Indexing is still scanning; coverage may be incomplete.".into());
            }
            if let Some(prev_gen) = expected_gen {
                if prev_gen != generation {
                    return Err(CandidateError::Inconsistent(
                        "The index changed during collection. Retry the search.".into(),
                    ));
                }
            } else {
                expected_gen = Some(generation);
            }
            if let Some(prev_total) = expected_total {
                if prev_total != total {
                    return Err(CandidateError::Inconsistent(
                        "The file count changed during collection. Retry the search.".into(),
                    ));
                }
            } else {
                expected_total = Some(total);
            }
            if offset == 0 && total == 0 && page_rows.is_empty() {
                break;
            }
            if page_rows.is_empty()
                || page_rows.len() > limit
                || offset.saturating_add(page_rows.len()) > total
            {
                return Err(CandidateError::Inconsistent(
                    "Inconsistent file page received from service.".into(),
                ));
            }
            offset = offset
                .checked_add(page_rows.len())
                .ok_or_else(|| CandidateError::Inconsistent("Offset overflow.".into()))?;
            for row in page_rows {
                raw_rows_seen += 1;
                if !seen_paths.insert(row.path().to_owned()) {
                    return Err(CandidateError::Inconsistent(
                        "Duplicate path received during paging.".into(),
                    ));
                }
                let row_bytes = estimated_row_bytes(&row);
                if raw_rows_seen > MAX_RAW_CANDIDATES
                    || retained_bytes.saturating_add(row_bytes) > MAX_RETAINED_BYTES
                {
                    partial = true;
                    break;
                }
                retained_bytes += row_bytes;
                rows.push(row);
            }
            on_progress(raw_rows_seen);
            if partial || offset == total {
                break;
            }
        } else {
            let IpcResponse::Search {
                generation,
                rows: page_rows,
                next_offset,
                corrected,
            } = resp
            else {
                return Err(CandidateError::Inconsistent(
                    "Unexpected reply while paging search results.".into(),
                ));
            };
            if let Some(prev_gen) = expected_gen {
                if prev_gen != generation {
                    return Err(CandidateError::Inconsistent(
                        "The index changed during collection. Retry the search.".into(),
                    ));
                }
            } else {
                expected_gen = Some(generation);
            }
            if page_index == 0 {
                if let Some(ref words) = corrected
                    && freeze.accept_corrected.as_deref() != Some(words.as_str())
                {
                    return Ok(CandidateReport {
                        rows: Vec::new(),
                        generation: Some(generation),
                        server_id,
                        corrected: Some(words.clone()),
                        needs_correction_consent: true,
                        partial: false,
                        uncertain_continuity,
                        coverage_warnings,
                        preferred_trimmed: freeze.preferred_trimmed,
                        raw_rows_seen: 0,
                    });
                }
                agreed_corrected = corrected;
            } else if agreed_corrected != corrected {
                return Err(CandidateError::Inconsistent(
                    "Spelling correction changed during collection. Retry the search.".into(),
                ));
            }
            if page_rows.len() > limit {
                return Err(CandidateError::Inconsistent(
                    "Service returned more rows than requested.".into(),
                ));
            }
            let expected_next = match next_offset {
                Some(next) => {
                    if page_rows.is_empty() || offset.checked_add(page_rows.len()) != Some(next) {
                        return Err(CandidateError::Inconsistent(
                            "Inconsistent continuation offset received from service.".into(),
                        ));
                    }
                    Some(next)
                }
                None => None,
            };
            for row in page_rows {
                raw_rows_seen += 1;
                if !seen_paths.insert(row.path().to_owned()) {
                    return Err(CandidateError::Inconsistent(
                        "Duplicate path received during paging.".into(),
                    ));
                }
                let row_bytes = estimated_row_bytes(&row);
                if raw_rows_seen > MAX_RAW_CANDIDATES
                    || retained_bytes.saturating_add(row_bytes) > MAX_RETAINED_BYTES
                {
                    partial = true;
                    break;
                }
                retained_bytes += row_bytes;
                rows.push(row);
            }
            on_progress(raw_rows_seen);
            if partial {
                break;
            }
            match expected_next {
                Some(next) => offset = next,
                None => break,
            }
        }
        page_index += 1;
    }

    coverage_warnings.sort();
    coverage_warnings.dedup();
    Ok(CandidateReport {
        rows,
        generation: expected_gen,
        server_id: expected_server,
        corrected: agreed_corrected,
        needs_correction_consent: false,
        partial,
        uncertain_continuity,
        coverage_warnings,
        preferred_trimmed: freeze.preferred_trimmed,
        raw_rows_seen,
    })
}

/// Token-aware replacement of `type:` chips that never splits inside quotes
/// (so `content:"uses type:file here"` stays untouched).
pub(super) fn token_active_filter(query: &str, known: &[(&str, &'static str)]) -> &'static str {
    let tokens = scan_client_tokens(query);
    for tok in tokens {
        if tok.quoted {
            continue;
        }
        let word = &query[tok.start..tok.end];
        if let Some((_, found)) = known
            .iter()
            .find(|(_, term)| !term.is_empty() && *term == word)
        {
            return found;
        }
    }
    ""
}

/// Token-aware replacement of `type:` chips preserving quoted phrases, local
/// clauses (`content:"..."`, `tag:"..."`), and original spacing/attachments
/// byte-for-byte so malformed attached tokens like `content:"a b"c` are never
/// silently repaired.
pub(super) fn token_with_filter(query: &str, term: &str, known: &[(&str, &str)]) -> String {
    let tokens = scan_client_tokens(query);
    let mut out = String::new();
    let mut cursor = 0usize;
    let mut removed_any = false;
    for tok in tokens {
        let raw = &query[tok.start..tok.end];
        if !tok.quoted && known.iter().any(|(_, k)| !k.is_empty() && *k == raw) {
            cursor = tok.end;
            removed_any = true;
            continue;
        }
        let gap = if removed_any {
            let g = &query[cursor..tok.start];
            removed_any = false;
            if out.is_empty() { g.trim_start() } else { g }
        } else {
            &query[cursor..tok.start]
        };
        out.push_str(gap);
        out.push_str(raw);
        cursor = tok.end;
    }
    if cursor < query.len() && !removed_any {
        out.push_str(&query[cursor..]);
    }
    let rest = out.trim_end();
    if term.is_empty() {
        rest.to_owned()
    } else if rest.is_empty() {
        format!("{term} ")
    } else {
        format!("{term} {rest}")
    }
}

/// Collects non-indexed local candidates by passing a direct local folder root
/// and its exclusions to a caller-provided inspection callback (no metadata
/// terms are dropped — refuses if `metadata_query` is non-empty).
#[allow(dead_code)]
pub(super) fn collect_local_walk(
    root: &std::path::Path,
    exclusions: &[String],
    metadata_query: &str,
    cancel: &AtomicBool,
    mut accept: impl FnMut(&std::path::Path) -> Result<bool, String>,
) -> Result<(Vec<String>, Vec<String>), CandidateError> {
    if !metadata_query.trim().is_empty() {
        return Err(CandidateError::Invalid(
            "Cannot drop metadata filters for a non-indexed folder walk.".into(),
        ));
    }
    let rules = ffinder_folder_index::parse_exclusions(exclusions)
        .map_err(|e| CandidateError::Invalid(e.to_owned()))?;
    let mut found = Vec::new();
    let mut warnings = Vec::new();
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            return Err(CandidateError::Cancelled);
        }
        if depth > 64 {
            warnings.push("Depth limit (64) reached.".into());
            continue;
        }
        let entries = match std::fs::read_dir(&dir) {
            Ok(it) => it,
            Err(err) => {
                warnings.push(format!("Unreadable folder {}: {err}", dir.display()));
                continue;
            }
        };
        for entry in entries {
            if cancel.load(Ordering::Relaxed) {
                return Err(CandidateError::Cancelled);
            }
            let Ok(entry) = entry else {
                warnings.push(format!("Skipped unreadable entry in {}", dir.display()));
                continue;
            };
            let path = entry.path();
            if ffinder_folder_index::path_matches_exclusions(root, &path, &rules) {
                continue;
            }
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                warnings.push(format!("Could not read metadata for {}", path.display()));
                continue;
            };
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if meta.file_attributes() & (0x400 | 0x1000 | 0x4_0000 | 0x40_0000) != 0 {
                    continue;
                }
            }
            if meta.is_dir() {
                stack.push((path, depth + 1));
            } else if meta.is_file() {
                if found.len() >= MAX_RAW_CANDIDATES {
                    warnings.push("Candidate limit reached.".into());
                    return Ok((found, warnings));
                }
                match accept(&path) {
                    Ok(true) => found.push(path.to_string_lossy().into_owned()),
                    Ok(false) => {}
                    Err(reason) => warnings.push(reason),
                }
            }
        }
    }
    Ok((found, warnings))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FFinderGuiApp, FFinderGuiState, search_view};
    use ffinder_core_model::ItemId;
    use std::sync::{Arc, Mutex};

    #[derive(Clone)]
    struct RecordingClient {
        requests: Arc<Mutex<Vec<IpcRequest>>>,
    }
    impl GuiIpcClient for RecordingClient {
        fn send(&mut self, request: IpcRequest) -> Result<IpcResponse, GuiServiceError> {
            self.requests.lock().unwrap().push(request.clone());
            match request {
                IpcRequest::Negotiate { .. } => Ok(IpcResponse::Negotiated {
                    version: ffinder_ipc::CURRENT_PROTOCOL_VERSION,
                }),
                IpcRequest::Status => Ok(IpcResponse::Status(ffinder_ipc::StatusResponse {
                    health: ffinder_ipc::ServiceHealth::Ready,
                    generation: Some(SnapshotGeneration::new(1)),
                    volumes: Vec::new(),
                    volume_statuses: Vec::new(),
                    client_sid: "S-1-5-21".into(),
                })),
                _ => Ok(IpcResponse::Search {
                    generation: SnapshotGeneration::new(1),
                    rows: Vec::new(),
                    next_offset: None,
                    corrected: None,
                }),
            }
        }
    }

    #[test]
    fn local_values_never_reach_ipc() {
        let requests = Arc::new(Mutex::new(Vec::new()));
        let client = RecordingClient {
            requests: requests.clone(),
        };
        let mut app = FFinderGuiApp::with_state(client, FFinderGuiState::new());
        app.last_refresh_attempt = Some(std::time::Instant::now());
        let local_cases = [
            r#"content:"secret phrase""#,
            r#"content:"uses type:file here" ext:txt"#,
            r#"content:"a b"c"#,
            r#"tag:"Tax 2026" ext:pdf"#,
            r#"-content:secret"#,
            r#"tag:"#,
            r#"content:"a" content:"b""#,
        ];
        for query in local_cases {
            app.state.set_search_text(query);
            app.submit_search(0);
            app.state.save_current_search_filter("Should not save");
            assert!(
                app.state.saved_filters().is_empty(),
                "must never persist local query: {query}"
            );
            assert!(app.state.profile_issue().is_some());
            // Filter chips must leave quoted local content and attached malformed tokens untouched.
            let updated = search_view::test_with_filter(query, "type:document");
            if query.contains(r#"content:"uses type:file here""#) {
                assert!(updated.contains(r#"content:"uses type:file here""#));
                assert_eq!(search_view::test_active_filter(query), "");
            }
            if query == r#"content:"a b"c"# {
                assert!(updated.contains(r#"content:"a b"c"#), "{updated}");
            }
        }
        // Drain background worker if anything was mistakenly sent.
        let mut sync_client = RecordingClient {
            requests: requests.clone(),
        };
        for query in local_cases {
            app.state.set_search_text(query);
            app.state.run_search(&mut sync_client);
        }
        for req in requests.lock().unwrap().iter() {
            if let IpcRequest::Search(search) = req {
                assert!(
                    !search.query.contains("tag:") && !search.query.contains("content:"),
                    "local term leaked to IPC: {:?}",
                    search.query
                );
            }
        }
    }

    struct ScriptedClient {
        replies: std::collections::VecDeque<
            Result<(IpcResponse, Option<ServerIdentity>), GuiServiceError>,
        >,
        seen: Vec<IpcRequest>,
    }
    impl ScriptedClient {
        fn new(
            replies: Vec<Result<(IpcResponse, Option<ServerIdentity>), GuiServiceError>>,
        ) -> Self {
            Self {
                replies: replies.into(),
                seen: Vec::new(),
            }
        }
    }
    impl GuiIpcClient for ScriptedClient {
        fn send(&mut self, request: IpcRequest) -> Result<IpcResponse, GuiServiceError> {
            self.send_tracked(request).map(|(r, _)| r)
        }
        fn send_tracked(
            &mut self,
            request: IpcRequest,
        ) -> Result<(IpcResponse, Option<ServerIdentity>), GuiServiceError> {
            self.seen.push(request);
            self.replies
                .pop_front()
                .expect("unexpected extra IPC request")
        }
    }

    fn make_rows(start: usize, count: usize) -> Vec<SearchResultRow> {
        (start..start + count)
            .map(|i| SearchResultRow::new(ItemId::new(i as u64 + 1), format!("C:/d/f{i:04}.txt")))
            .collect()
    }

    #[test]
    fn candidate_offset_uses_service_rows_not_local_matches() {
        let srv = Some(ServerIdentity {
            pid: 100,
            start_time: 500,
        });
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 30).unwrap();
        let generation = SnapshotGeneration::new(7);

        // 1,201 service rows delivered across shortened frames (400 + 400 + 401); only row 1,200 matches locally.
        let mut client = ScriptedClient::new(vec![
            Ok((
                IpcResponse::Search {
                    generation,
                    rows: make_rows(0, 400),
                    next_offset: Some(400),
                    corrected: None,
                },
                srv,
            )),
            Ok((
                IpcResponse::Search {
                    generation,
                    rows: make_rows(400, 400),
                    next_offset: Some(800),
                    corrected: None,
                },
                srv,
            )),
            Ok((
                IpcResponse::Search {
                    generation,
                    rows: make_rows(800, 401),
                    next_offset: None,
                    corrected: None,
                },
                srv,
            )),
        ]);
        let freeze = freeze_request(
            "ext:txt modified:today",
            "ext:txt modified:today",
            None,
            (0..210).map(|i| format!("C:/p/{i}")).collect(),
            None,
            Vec::new(),
            1,
            today,
        )
        .unwrap();
        assert!(freeze.preferred_trimmed);
        assert_eq!(freeze.preferred.len(), MAX_PREFERRED_PATHS);
        assert_eq!(
            freeze.metadata_query,
            "ext:txt modified:2026-12-30..2026-12-30"
        );
        let report =
            collect_candidates(&mut client, &freeze, &AtomicBool::new(false), |_| {}).unwrap();
        assert_eq!(report.raw_rows_seen, 1201);
        assert_eq!(report.rows.len(), 1201);
        assert!(report.can_authorize_whole_query_write());
        let local_hits: Vec<_> = report
            .rows
            .iter()
            .filter(|r| r.path().ends_with("f1200.txt"))
            .collect();
        assert_eq!(local_hits.len(), 1);
        let offsets: Vec<usize> = client
            .seen
            .iter()
            .map(|r| match r {
                IpcRequest::Search(s) => s.page.offset,
                _ => panic!(),
            })
            .collect();
        assert_eq!(offsets, vec![0, 400, 800]);

        // Server restart reusing same generation must be rejected.
        let mut restarted = ScriptedClient::new(vec![
            Ok((
                IpcResponse::Search {
                    generation,
                    rows: make_rows(0, 10),
                    next_offset: Some(10),
                    corrected: None,
                },
                srv,
            )),
            Ok((
                IpcResponse::Search {
                    generation,
                    rows: make_rows(10, 1),
                    next_offset: None,
                    corrected: None,
                },
                Some(ServerIdentity {
                    pid: 101,
                    start_time: 600,
                }),
            )),
        ]);
        assert!(matches!(
            collect_candidates(&mut restarted, &freeze, &AtomicBool::new(false), |_| {}),
            Err(CandidateError::Inconsistent(_))
        ));

        // Gapped offset must be rejected.
        let mut gapped = ScriptedClient::new(vec![Ok((
            IpcResponse::Search {
                generation,
                rows: make_rows(0, 5),
                next_offset: Some(6),
                corrected: None,
            },
            srv,
        ))]);
        assert!(matches!(
            collect_candidates(&mut gapped, &freeze, &AtomicBool::new(false), |_| {}),
            Err(CandidateError::Inconsistent(_))
        ));

        // Typo correction requires consent and replays the ORIGINAL query.
        let mut typo = ScriptedClient::new(vec![Ok((
            IpcResponse::Search {
                generation,
                rows: make_rows(0, 1),
                next_offset: None,
                corrected: Some("report".into()),
            },
            srv,
        ))]);
        let freeze_typo = freeze_request(
            "reprot -draft ext:pdf",
            "reprot -draft ext:pdf",
            None,
            Vec::new(),
            None,
            Vec::new(),
            2,
            today,
        )
        .unwrap();
        let consent =
            collect_candidates(&mut typo, &freeze_typo, &AtomicBool::new(false), |_| {}).unwrap();
        assert!(consent.needs_correction_consent);
        assert_eq!(consent.corrected.as_deref(), Some("report"));
        assert!(!consent.can_authorize_whole_query_write());

        let mut typo_accepted = ScriptedClient::new(vec![Ok((
            IpcResponse::Search {
                generation,
                rows: make_rows(0, 1),
                next_offset: None,
                corrected: Some("report".into()),
            },
            srv,
        ))]);
        let freeze_ok = freeze_request(
            "reprot -draft ext:pdf",
            "reprot -draft ext:pdf",
            None,
            Vec::new(),
            Some("report".into()),
            Vec::new(),
            3,
            today,
        )
        .unwrap();
        let ok = collect_candidates(
            &mut typo_accepted,
            &freeze_ok,
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap();
        assert!(!ok.needs_correction_consent);
        let IpcRequest::Search(sent) = &typo_accepted.seen[0] else {
            panic!()
        };
        assert_eq!(sent.query, "reprot -draft ext:pdf");

        // FilePage preview must be refused; changing total must be rejected.
        let browse_freeze =
            freeze_request("", "", None, Vec::new(), None, Vec::new(), 4, today).unwrap();
        let mut preview_client = ScriptedClient::new(vec![Ok((
            IpcResponse::FilePage {
                generation,
                rows: make_rows(0, 1),
                total: 1,
                scanning: true,
                preview: true,
            },
            srv,
        ))]);
        assert!(matches!(
            collect_candidates(
                &mut preview_client,
                &browse_freeze,
                &AtomicBool::new(false),
                |_| {}
            ),
            Err(CandidateError::Inconsistent(_))
        ));

        let mut drift_client = ScriptedClient::new(vec![
            Ok((
                IpcResponse::FilePage {
                    generation,
                    rows: make_rows(0, 100),
                    total: 150,
                    scanning: false,
                    preview: false,
                },
                srv,
            )),
            Ok((
                IpcResponse::FilePage {
                    generation,
                    rows: make_rows(100, 50),
                    total: 151,
                    scanning: false,
                    preview: false,
                },
                srv,
            )),
        ]);
        assert!(matches!(
            collect_candidates(
                &mut drift_client,
                &browse_freeze,
                &AtomicBool::new(false),
                |_| {}
            ),
            Err(CandidateError::Inconsistent(_))
        ));
    }
}
