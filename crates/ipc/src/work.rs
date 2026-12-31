//! Bounded long-running requests for the interruptible server. Pipe handles
//! and mutable service state stay on the serving thread.
use super::*;
use ffinder_query_engine::SavedState;
use indexing::{IndexAction, Publication, checked_status, scan_age};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

pub(super) const MAX_PENDING_CLIENTS: usize = 4;
// Scans and retiring snapshots have no completion event, so they are polled.
pub(super) const COMPLETION_POLL_MS: u32 = 5;

pub(super) struct Reply {
    pub pipe: PipeHandle,
    pub id: RequestId,
    pub version: u8,
    pub search_offset: usize,
}

impl Reply {
    pub fn send(self, response: IpcResponse) -> Result<(), PipeTransportError> {
        // Each instance carries exactly one reply. Closing the server end
        // leaves buffered bytes for the client. An explicit disconnect
        // discards them, and flushing can wait forever for a stalled reader.
        let mut envelope = IpcEnvelope::response(self.id, response);
        envelope.version = self.version;
        loop {
            let bytes = envelope.encode();
            if bytes.len() <= PipeFrame::MAX_PAYLOAD_BYTES {
                return self.pipe.write_frame(&bytes);
            }
            // Long paths and metadata can exceed the frame budget even
            // when the requested number of rows is within the page limit.
            if let IpcPayload::Response(IpcResponse::Search {
                rows, next_offset, ..
            }) = &mut envelope.payload
                && rows.len() > 1
            {
                rows.truncate(rows.len() / 2);
                *next_offset = Some(self.search_offset.saturating_add(rows.len()));
                continue;
            }
            if let IpcPayload::Response(IpcResponse::FilePage { rows, .. }) = &mut envelope.payload
                && rows.len() > 1
            {
                rows.truncate(rows.len() / 2);
                continue;
            }
            envelope.payload = IpcPayload::Response(IpcResponse::Error {
                code: IpcErrorCode::RequestTooLarge,
                message: "response exceeds the IPC frame size".into(),
            });
        }
    }
}

/// Marks a search finished and wakes the serving thread, also on panic. The
/// flag is needed because the event fires before the thread itself has exited.
struct SearchDone {
    finished: Arc<AtomicBool>,
    event: Arc<OwnedEventHandle>,
}

impl Drop for SearchDone {
    fn drop(&mut self) {
        self.finished.store(true, Ordering::Release);
        self.event.signal();
    }
}

struct Search {
    id: Option<String>,
    finished: Arc<AtomicBool>,
    token: Arc<CancellationToken>,
    worker: JoinHandle<IpcResponse>,
    reply: Reply,
    cancelled: bool,
}

/// The last successful full scan of a folder.
struct FullScan {
    state: SavedState,
    status: Option<FolderRootStatus>,
    saved: Instant,
    /// The journal position that was saved then.
    saved_at: i64,
    /// Loaded from disk and not checked since.
    restored: bool,
}

impl FullScan {
    fn journal_can_tell(&self) -> bool {
        self.state.journal.is_some()
            && (self.restored || scan_age(&self.state) < FULL_SCAN_INTERVAL)
    }

    fn position(&self) -> i64 {
        self.state.journal.map_or(0, |(_, position)| position)
    }

    fn must_save(&self) -> bool {
        self.restored
            || self.saved.elapsed() >= SAVE_INTERVAL
            || self.position() - self.saved_at >= SAVE_JOURNAL_BYTES
    }
}

/// How often the changes and the journal position are saved. After a restart
/// the journal must still reach back to that position.
const SAVE_INTERVAL: Duration = Duration::from_secs(30 * 60);

/// Windows keeps 32 MB of changes by default, which a busy drive fills within
/// half an hour. Save well before that.
const SAVE_JOURNAL_BYTES: i64 = 8 * 1024 * 1024;

/// The journal does not cover everything, for example a second name of the
/// same file, so a full scan still runs once a day.
const FULL_SCAN_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ScanKind {
    Full,
    Remove,
    /// Loads the saved index.
    Restore,
    /// Rechecks single paths that the watcher reported.
    Paths,
    /// Rechecks the folders that the change journal reports.
    Journal,
}

struct Scan {
    kind: ScanKind,
    preview: Option<indexing::LivePreview>,
    id: String,
    started: Instant,
    stop: Arc<FolderScanCancellation>,
    worker: JoinHandle<Result<Publication, IpcResponse>>,
    reply: Option<Reply>,
}

pub(super) struct Work {
    pub search_done: Arc<OwnedEventHandle>,
    searches: Vec<Search>,
    scan: Option<Scan>,
    retiring: Option<JoinHandle<()>>,
    waiting: BTreeMap<String, (IndexAction, Reply)>,
    history: health::History,
    restore: std::collections::BTreeSet<String>,
    /// The earliest time for a full scan that a single change asks for.
    scan_after: BTreeMap<String, Instant>,
    full_scans: BTreeMap<String, FullScan>,
    /// The earliest time for the next recheck of changed paths.
    patch_after: BTreeMap<String, Instant>,
    /// Folders that wait for a full scan. Other changes still go through.
    postponed: std::collections::BTreeSet<String>,
    deferred_since: Option<Instant>,
}

/// Such scans use at most a tenth of the time, and so do rechecks of changed
/// paths. A file that keeps changing would otherwise keep a large drive busy
/// without end, because every recheck looks through all rows of the folder.
const PAUSE_FACTOR: u32 = 9;

/// A scan can fail at once, for example when the index is full. The next
/// single change must not start it again right away.
const FAILED_SCAN_PAUSE: Duration = Duration::from_secs(300);

fn busy() -> IpcResponse {
    IpcResponse::Error {
        code: IpcErrorCode::RequestTooLarge,
        message: "concurrent request limit reached; retry shortly".into(),
    }
}

impl Work {
    pub fn new(service: &ServiceCore) -> Result<Self, PipeTransportError> {
        Ok(Self {
            search_done: Arc::new(OwnedEventHandle::new_auto_reset()?),
            history: health::History::load(service),
            restore: if service
                .folder_root_config
                .as_ref()
                .is_some_and(|config| config.borrow().cache.is_some())
            {
                service.pending_scans.borrow().iter().cloned().collect()
            } else {
                Default::default()
            },
            searches: Vec::new(),
            scan: None,
            retiring: None,
            waiting: BTreeMap::new(),
            scan_after: BTreeMap::new(),
            patch_after: BTreeMap::new(),
            full_scans: BTreeMap::new(),
            postponed: Default::default(),
            deferred_since: None,
        })
    }
    pub fn running(&self) -> bool {
        self.scan.is_some() || self.retiring.is_some() || !self.searches.is_empty()
    }

    fn defer_for_search(&mut self, busy: bool, now: Instant) -> bool {
        if !busy {
            self.deferred_since = None;
            return false;
        }
        now.duration_since(*self.deferred_since.get_or_insert(now)) < Duration::from_millis(500)
    }

    /// A patch finishes in moments and is not reported as a scan.
    fn scanning(&self) -> bool {
        self.scan
            .as_ref()
            .is_some_and(|scan| matches!(scan.kind, ScanKind::Full | ScanKind::Restore))
    }

    /// The status of each folder with what this scheduler knows about it.
    fn reported_roots(&self, service: &ServiceCore) -> Vec<FolderRootStatus> {
        let scanning = |id: &str| self.scanning() && self.scan.as_ref().is_some_and(|s| s.id == id);
        let mut roots = service.reported_roots(|id| scanning(id) || self.postponed.contains(id));
        for root in &mut roots {
            if scanning(&root.id) {
                add_detail(root, "scanning");
            }
            if service.pending_scans.borrow().contains(&root.id) {
                add_detail(root, "scan queued");
            }
            if let Some(record) = self.history.records.get(&root.id)
                && let Some(at) = chrono::DateTime::from_timestamp(record.at as i64, 0)
            {
                let noun = if record.count == 1 {
                    "entry"
                } else {
                    "entries"
                };
                add_detail(
                    root,
                    &format!(
                        "last complete scan {} UTC, {} {noun} in {}ms",
                        at.format("%Y-%m-%d %H:%M:%S"),
                        record.count,
                        record.millis
                    ),
                );
            }
            if service
                .folder_root_config
                .as_ref()
                .is_some_and(|c| c.borrow().cache_error)
            {
                add_detail(
                    root,
                    "Cache recovery failed. Inspect the cache directory before removing folders.",
                );
            }
            if self.history.unavailable {
                add_detail(root, "saved scan history unavailable");
            }
        }
        roots
    }

    pub fn dispatch(
        &mut self,
        service: &ServiceCore,
        client: CapturedClientIdentity,
        request: IpcRequest,
        reply: Reply,
    ) -> Result<(), PipeTransportError> {
        let pending = self.searches.len()
            + self.waiting.len()
            + usize::from(self.scan.as_ref().is_some_and(|s| s.reply.is_some()));
        let full = pending
            >= service
                .limits
                .max_concurrent_requests
                .min(MAX_PENDING_CLIENTS);
        match request {
            IpcRequest::Cache(action) if action != CacheAction::Status => {
                if self.scan.is_some() {
                    return reply.send(IpcResponse::Error{code:IpcErrorCode::AlreadyExists,message:"An index update is running. Try the cache change again when it finishes.".into()});
                }
                let response = service.handle_cache(action);
                if matches!(response, IpcResponse::CacheStatus { .. }) {
                    self.restore.clear();
                }
                reply.send(response)
            }
            IpcRequest::FolderRoots => {
                let roots = self.reported_roots(service);
                reply.send(IpcResponse::FolderRoots { roots })
            }
            IpcRequest::Search(request) => {
                if full {
                    return reply.send(busy());
                }
                let id = request.cancellation_id.clone();
                if id.is_some() && self.searches.iter().any(|search| search.id == id) {
                    return reply.send(IpcResponse::Error {
                        code: IpcErrorCode::AlreadyExists,
                        message: "search ID is already active".into(),
                    });
                }
                let mut job = match service.prepare_search(request) {
                    Ok(job) => job,
                    Err(response) => return reply.send(response),
                };
                job.scanning = !service.paused_at(indexing::unix_seconds())
                    && (self.scanning() || !service.pending_scans.borrow().is_empty());
                job.preview = self.scan.as_ref().and_then(|s| s.preview.clone());
                let token = Arc::new(CancellationToken::new());
                let cancel = Arc::clone(&token);
                let finished = Arc::new(AtomicBool::new(false));
                let done = SearchDone {
                    finished: Arc::clone(&finished),
                    event: Arc::clone(&self.search_done),
                };
                let Ok(worker) = thread::Builder::new().spawn(move || {
                    let _done = done;
                    job.run(&cancel)
                }) else {
                    return reply.send(busy());
                };
                self.searches.push(Search {
                    id,
                    finished,
                    token,
                    worker,
                    reply,
                    cancelled: false,
                });
                Ok(())
            }
            IpcRequest::Cancel(request) => {
                if let Some(search) = self.searches.iter_mut().find(|s| {
                    s.id.as_ref() == Some(&request.cancellation_id)
                        && !s.cancelled
                        && !s.worker.is_finished()
                }) {
                    search.token.cancel();
                    search.cancelled = true;
                    reply.send(IpcResponse::Cancelled)
                } else {
                    reply.send(cancellation_not_found())
                }
            }
            IpcRequest::FolderExclusions {
                ref id,
                exclusions: Some(_),
            } => {
                // Every worker publishes a complete generation. Only a
                // background update of this same location can be replaced
                // by the new rules without losing unrelated work or a reply.
                if self.scan.as_ref().is_some_and(|scan| {
                    scan.id != *id || scan.reply.is_some() || scan.kind == ScanKind::Remove
                }) && service.owns_index(&client.sid)
                {
                    return reply.send(IpcResponse::Error {
                        code: IpcErrorCode::AlreadyExists,
                        message: "An index update is in progress. Your exclusions were not saved. Please try again when the update finishes.".into(),
                    });
                }
                let id = id.clone();
                let previous = service.query_engine.borrow().clone();
                let before = *service.generation.borrow();
                let response =
                    service.handle_request_for_client(&client.sid, client.is_admin, request);
                if *service.generation.borrow() != before {
                    self.restore.remove(&id);
                    self.full_scans.remove(&id);
                    self.postponed.remove(&id);
                    self.history.records.remove(&id);
                    self.history.save(service);
                    if let Some(scan) = &mut self.scan
                        && scan.id == id
                    {
                        scan.preview = None;
                        scan.stop.cancel();
                    }
                    for search in &mut self.searches {
                        search.token.cancel();
                        search.cancelled = true;
                    }
                    let _ = thread::Builder::new().spawn(move || drop(previous));
                }
                reply.send(response)
            }
            IpcRequest::FolderRootRemove { ref id }
            | IpcRequest::FolderRootReconcile {
                ref id,
                force: true,
            }
            | IpcRequest::FolderRootRebuild {
                ref id,
                force: true,
            } => {
                if full {
                    return reply.send(busy());
                }
                if self.waiting.contains_key(id) {
                    return reply.send(IpcResponse::Error {
                        code: IpcErrorCode::AlreadyExists,
                        message: "scan already queued".into(),
                    });
                }
                if service.folder_root_config_for_id(id).is_none() {
                    return reply.send(IpcResponse::Error {
                        code: IpcErrorCode::NotFound,
                        message: "folder root id was not found".into(),
                    });
                }
                let action = match request {
                    IpcRequest::FolderRootRemove { .. } => IndexAction::Remove,
                    IpcRequest::FolderRootRebuild { .. } => IndexAction::Rebuild,
                    _ => IndexAction::Reconcile,
                };
                if action != IndexAction::Remove && service.paused_at(indexing::unix_seconds()) {
                    return reply.send(controls::paused_error());
                }
                service.queue_folder_scan(id.clone());
                self.waiting.insert(id.clone(), (action, reply));
                Ok(())
            }
            request => {
                let adding = matches!(
                    request,
                    IpcRequest::FolderRootAdd { .. } | IpcRequest::FolderSetup { .. }
                );
                let response =
                    service.handle_request_for_client(&client.sid, client.is_admin, request);
                if adding
                    && matches!(
                        response,
                        IpcResponse::FolderRootChanged { .. } | IpcResponse::FolderRoots { .. }
                    )
                    && !self.history.records.is_empty()
                {
                    self.history.save(service);
                }
                reply.send(response)
            }
        }
    }

    /// Remembers up to where a folder is known to be current.
    fn note_checked(
        &mut self,
        service: &ServiceCore,
        id: &str,
        kind: ScanKind,
        state: SavedState,
        response: &IpcResponse,
    ) {
        let done = matches!(
            response,
            IpcResponse::FolderRootReconciled { .. } | IpcResponse::FolderRootRebuilt { .. }
        );
        if kind == ScanKind::Journal {
            if let Some(last) = self.full_scans.get_mut(id).filter(|_| done) {
                last.state = state;
                last.restored = false;
                // An overflow or a return from offline is dealt with now.
                if let Some(status) = last.status.clone() {
                    service.replace_folder_root_status(status);
                }
            }
        } else if kind != ScanKind::Paths {
            self.full_scans.remove(id);
            let restored = kind == ScanKind::Restore;
            if done && (!restored || state.journal.is_some()) {
                let roots = service.folder_roots.borrow();
                let status = roots.iter().find(|root| root.id == id).cloned();
                drop(roots);
                let status = if restored {
                    status.map(|status| checked_status(status, &state))
                } else {
                    status
                };
                let last = FullScan {
                    state,
                    status,
                    saved: Instant::now(),
                    saved_at: state.journal.map_or(0, |(_, position)| position),
                    restored,
                };
                self.full_scans.insert(id.to_owned(), last);
            }
        }
    }

    pub fn poll(&mut self, service: &ServiceCore) {
        service.poll_registrations();
        let paused = service.paused_at(indexing::unix_seconds());
        while let Some(index) = self
            .searches
            .iter()
            .position(|s| s.finished.load(Ordering::Acquire))
        {
            let search = self.searches.swap_remove(index);
            let result = search.worker.join().unwrap_or_else(|_| cancelled_search());
            let _ = search.reply.send(if search.cancelled {
                cancelled_search()
            } else {
                result
            });
        }
        if let Some(scan) = &mut self.scan {
            if paused && !matches!(scan.kind, ScanKind::Remove | ScanKind::Restore) {
                scan.preview = None;
                scan.stop.cancel();
                service.queue_folder_scan(scan.id.clone());
            }
            scan.stop.set_foreground_busy(!self.searches.is_empty());
        }
        if self.scan.as_ref().is_some_and(|s| s.worker.is_finished()) {
            let scan = self.scan.take().unwrap();
            let result = scan.worker.join().unwrap_or_else(|_| {
                Err(IpcResponse::Error {
                    code: IpcErrorCode::PermissionDenied,
                    message: "scan worker failed".into(),
                })
            });
            if paused && !matches!(scan.kind, ScanKind::Remove | ScanKind::Restore) {
                if let Some(reply) = scan.reply {
                    let _ = reply.send(controls::paused_error());
                }
                return;
            }
            let complete = result
                .as_ref()
                .is_ok_and(|publication| publication.complete);
            // Keep the old snapshot alive through the swap. Releasing its
            // posting lists here can otherwise stall every connected client.
            let previous = service.query_engine.borrow().clone();
            let state = result
                .as_ref()
                .map_or_else(|_| SavedState::default(), |publication| publication.state);
            let failed = result.is_err();
            // The first check after a restore. It has to catch up at once.
            let catching_up = scan.kind == ScanKind::Journal
                && self
                    .full_scans
                    .get(&scan.id)
                    .is_some_and(|last| last.restored);
            let refused =
                failed && !catching_up && matches!(scan.kind, ScanKind::Paths | ScanKind::Journal);
            let requested = service.pending_scans.borrow().contains(&scan.id);
            let response = service.finish_update(&scan.id, result);
            self.note_checked(service, &scan.id, scan.kind, state, &response);
            if matches!(scan.kind, ScanKind::Full | ScanKind::Restore) {
                let mut pause = scan.started.elapsed() * PAUSE_FACTOR;
                if failed {
                    pause = pause.max(FAILED_SCAN_PAUSE);
                }
                self.scan_after
                    .insert(scan.id.clone(), Instant::now() + pause);
            } else if !catching_up {
                self.patch_after.insert(
                    scan.id.clone(),
                    Instant::now() + scan.started.elapsed() * PAUSE_FACTOR,
                );
            }
            if refused && !requested {
                service
                    .pending_scans
                    .borrow_mut()
                    .retain(|id| *id != scan.id);
                let journal_can_tell = self
                    .full_scans
                    .get(&scan.id)
                    .is_some_and(FullScan::journal_can_tell);
                if scan.kind == ScanKind::Paths && journal_can_tell {
                    service.queue_folder_check(scan.id.clone(), None);
                } else {
                    self.postponed.insert(scan.id.clone());
                }
            }
            if let IpcResponse::FolderRootRemoved { id } = &response {
                self.history.records.remove(id);
                self.history.save(service);
                // In-flight snapshots may still contain this root.
                for search in &mut self.searches {
                    search.token.cancel();
                    search.cancelled = true;
                }
                if let Some((_, waiting)) = self.waiting.remove(id) {
                    let _ = waiting.send(IpcResponse::Error {
                        code: IpcErrorCode::NotFound,
                        message: "folder removed".into(),
                    });
                }
            }

            self.retiring = thread::Builder::new().spawn(move || drop(previous)).ok();
            if complete
                && let IpcResponse::FolderRootReconciled {
                    indexed_entries, ..
                }
                | IpcResponse::FolderRootRebuilt {
                    indexed_entries, ..
                } = &response
            {
                self.history
                    .record(service, &scan.id, *indexed_entries, scan.started.elapsed());
            }
            if let Some(reply) = scan.reply {
                let mut response = response;
                if let IpcResponse::FolderRootReconciled { root, .. }
                | IpcResponse::FolderRootRebuilt { root, .. } = &mut response
                    && let Some(now) = self
                        .reported_roots(service)
                        .into_iter()
                        .find(|now| now.id == root.id)
                {
                    *root = now;
                }
                let _ = reply.send(response);
            }
        }
        if self.scan.is_some()
            || self
                .retiring
                .as_ref()
                .is_some_and(|handle| !handle.is_finished())
        {
            return;
        }
        self.retiring = None;
        let now = Instant::now();
        if self.defer_for_search(!self.searches.is_empty(), now) {
            return;
        }
        self.postponed.retain(|id| {
            let wait = self.scan_after.get(id).is_some_and(|after| *after > now);
            if !wait {
                service.queue_folder_scan(id.clone());
            }
            wait
        });
        // Saved folders are loaded first. Then come the short journal checks,
        // so that a restored folder does not wait for the scan of another.
        // Scans go before paths: they cover them and cannot be starved by a
        // steady stream of edits.
        let mut scans = service.pending_scans.borrow_mut();
        let mut checks = service.pending_checks.borrow_mut();
        let next = scans.iter().position(|id| {
            self.restore.contains(id)
                || self
                    .waiting
                    .get(id)
                    .is_some_and(|(action, _)| *action == IndexAction::Remove)
                || (!paused && !service.waiting_for_watcher(id, now))
        });
        let restoring = next.is_some_and(|at| self.restore.contains(&scans[at]));
        if paused && next.is_none() {
            return;
        }
        let journal = checks
            .keys()
            .filter(|id| !paused && !restoring && !scans.contains(id))
            .find(|id| {
                self.full_scans
                    .get(*id)
                    .is_some_and(FullScan::journal_can_tell)
            })
            .cloned();
        let mut since = None;
        let mut save = false;
        let queued = if let Some(id) = journal {
            checks.remove(&id);
            if let Some(last) = self.full_scans.get_mut(&id) {
                since = Some(last.state);
                save = last.must_save();
                if save {
                    last.saved = Instant::now();
                    last.saved_at = last.position();
                }
            }
            Some(id)
        } else {
            next.and_then(|at| scans.remove(at)).or_else(|| {
                while let Some(id) = checks.keys().find(|id| !scans.contains(*id)).cloned() {
                    let full_scan_age = checks.remove(&id).unwrap();
                    let recent = self.full_scans.get(&id).is_some_and(|last| {
                        let age = scan_age(&last.state);
                        age < FULL_SCAN_INTERVAL && full_scan_age.is_some_and(|enough| age < enough)
                    });
                    if !recent {
                        return Some(id);
                    }
                }
                None
            })
        };
        drop((scans, checks));
        let (id, paths) = if let Some(id) = queued {
            if since.is_some() {
                (id, Some(ChangedPaths::new()))
            } else {
                service.pending_paths.borrow_mut().remove(&id);
                self.postponed.remove(&id);
                (id, None)
            }
        } else {
            let mut pending = service.pending_paths.borrow_mut();
            let next = pending
                .keys()
                .find(|id| self.patch_after.get(*id).is_none_or(|after| *after <= now))
                .cloned();
            let Some((id, paths)) = next.and_then(|id| pending.remove_entry(&id)) else {
                return;
            };
            (id, Some(paths))
        };
        let patch = paths.is_some();
        let (action, reply) = if patch {
            (IndexAction::Patch, None)
        } else {
            let restoring = self.restore.remove(&id);
            match self.waiting.remove(&id) {
                None if restoring => (IndexAction::Restore, None),
                Some((action, reply)) => (action, Some(reply)),
                None => (IndexAction::Reconcile, None),
            }
        };
        if action != IndexAction::Restore && !patch {
            // A live scan covers all changes queued before it starts. Changes
            // arriving after this point remain queued for a follow-up check.
            service.pending_checks.borrow_mut().remove(&id);
        }
        let stop = Arc::new(FolderScanCancellation::new());
        let cancel = Arc::clone(&stop);
        let mut preview = None;
        let result = service.prepare_update(&id, action).and_then(|mut job| {
            job.paths = paths.unwrap_or_default();
            job.since = since;
            job.save = save;
            preview = job.preview.clone();
            thread::Builder::new()
                .spawn(move || job.run(&cancel))
                .map_err(|_| busy())
        });
        match result {
            Ok(worker) => {
                self.scan = Some(Scan {
                    kind: match action {
                        IndexAction::Restore => ScanKind::Restore,
                        IndexAction::Remove => ScanKind::Remove,
                        IndexAction::Patch if since.is_some() => ScanKind::Journal,
                        IndexAction::Patch => ScanKind::Paths,
                        _ => ScanKind::Full,
                    },
                    preview,
                    started: Instant::now(),
                    id,
                    stop,
                    worker,
                    reply,
                })
            }
            Err(response) => {
                if let Some(reply) = reply {
                    let _ = reply.send(response);
                }
            }
        }
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        for search in &self.searches {
            search.token.cancel();
        }
        if let Some(scan) = &self.scan {
            scan.stop.cancel();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn location() -> (tempfile::TempDir, ServiceCore) {
        let dir = tempfile::tempdir().unwrap();
        let service = ServiceCore::new(ServiceState::ready(
            SnapshotGeneration::new(1),
            vec![],
            vec![],
        ));
        service.handle_request(
            ClientIdentity::service(),
            IpcRequest::FolderRootAdd {
                id: "files".into(),
                path: dir.path().to_string_lossy().to_string(),
            },
        );
        std::fs::write(dir.path().join("first.txt"), "1").unwrap();
        service.queue_folder_scan("files".into());
        (dir, service)
    }

    #[test]
    fn pause_blocks_scans_until_expiry_and_reconciles_after_a_long_gap() {
        let (_dir, service) = location();
        let mut work = Work::new(&service).unwrap();
        let now = indexing::unix_seconds();
        for (action, seconds) in [
            (IndexingAction::Pause15, 900),
            (IndexingAction::Pause60, 3600),
        ] {
            service.handle_indexing(action, now);
            assert!(service.paused_at(now + seconds - 1));
            work.poll(&service);
            assert!(work.scan.is_none());
            assert!(!service.paused_at(now + seconds + 10000));
            assert_eq!(
                service.pending_checks.borrow_mut().remove("files"),
                Some(None)
            );
        }
        work.poll(&service);
        assert!(work.scan.is_some());
        service.handle_indexing(IndexingAction::PauseUntilResumed, now);
        assert!(service.paused_at(now + 100000));
        work.poll(&service);
        assert!(service.pending_scans.borrow().contains(&"files".to_owned()));
    }

    #[test]
    fn registered_watcher_keeps_edits_during_initial_scan_without_a_second_scan() {
        let (dir, service) = location();
        let (ready, registered) = std::sync::mpsc::channel();
        service.await_folder_watcher("files".into(), registered);
        let mut work = Work::new(&service).unwrap();
        work.poll(&service);
        assert!(work.scan.is_none());
        ready.send(()).unwrap();
        work.poll(&service);
        assert_eq!(work.scan.as_ref().unwrap().kind, ScanKind::Full);
        let deadline = Instant::now() + Duration::from_secs(5);
        while !work.scan.as_ref().unwrap().worker.is_finished() {
            assert!(Instant::now() < deadline);
            thread::yield_now();
        }
        let added = dir.path().join("second.txt");
        std::fs::write(&added, "2").unwrap();
        service.queue_folder_paths("files", [(added, true)]);
        loop {
            work.poll(&service);
            if let Some(last) = work.full_scans.get_mut("files") {
                last.state.journal = None;
            }
            assert!(
                work.scan
                    .as_ref()
                    .is_none_or(|scan| scan.kind == ScanKind::Paths)
            );
            if !work.running() {
                break;
            }
            assert!(Instant::now() < deadline);
        }
        assert_eq!(
            service.query_engine.borrow().as_ref().unwrap().file_count(),
            2
        );
        service.queue_folder_check("files".into(), None);
        work.poll(&service);
        assert_eq!(work.scan.as_ref().unwrap().kind, ScanKind::Full);
    }

    #[test]
    fn a_scan_is_announced_until_the_folder_was_read() {
        let (dir, service) = location();
        let mut work = Work::new(&service).unwrap();
        let notice = |work: &Work| scan_notice(&work.reported_roots(&service));
        let expected = Some(format!(
            "scan not finished for {}; matches there can be missing",
            dir.path().display()
        ));
        let deadline = Instant::now() + Duration::from_secs(10);
        for _ in 0..2 {
            assert_eq!(notice(&work), expected);
            work.poll(&service);
            assert!(work.scanning());
            assert_eq!(notice(&work), expected);
            while work.running() {
                assert!(Instant::now() < deadline);
                thread::yield_now();
                work.poll(&service);
            }
            assert_eq!(notice(&work), None);
            service.queue_folder_scan("files".into());
        }
    }

    #[test]
    fn a_folder_is_fresh_only_when_scanned_watched_and_without_open_work() {
        let (dir, service) = location();
        let mut work = Work::new(&service).unwrap();
        let settle = |work: &mut Work| {
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                work.poll(&service);
                if !work.running() {
                    break;
                }
                assert!(Instant::now() < deadline);
                thread::yield_now();
            }
        };
        let fresh = |work: &Work| {
            let root = work.reported_roots(&service).remove(0);
            assert_eq!(
                root.freshness == FolderRootFreshness::Fresh,
                !root.detail.unwrap_or_default().contains("stale")
            );
            root.freshness == FolderRootFreshness::Fresh
        };
        let event = |kind| {
            service.handle_request(
                ClientIdentity::service(),
                IpcRequest::FolderRootWatchEvent {
                    id: "files".into(),
                    kind,
                    path: String::new(),
                },
            );
        };

        // Scanned, but nothing watches it yet.
        settle(&mut work);
        assert!(!fresh(&work));
        let (ready, registered) = std::sync::mpsc::channel();
        service.await_folder_watcher("files".into(), registered);
        ready.send(()).unwrap();
        settle(&mut work);
        assert!(fresh(&work));

        // A routine check is no doubt, missed changes are.
        service.queue_folder_check("files".into(), Some(Duration::MAX));
        assert!(fresh(&work));
        service.queue_folder_check("files".into(), None);
        assert!(!fresh(&work));
        settle(&mut work);
        assert!(fresh(&work));
        service.queue_folder_scan("files".into());
        assert!(!fresh(&work));
        work.poll(&service);
        assert!(work.scanning() && !fresh(&work));
        settle(&mut work);
        assert!(fresh(&work));
        work.postponed.insert("files".into());
        assert!(!fresh(&work));
        work.postponed.clear();

        // Without a watcher, a new scan proves nothing about later changes.
        event(FolderRootWatchEventKind::Offline);
        service.queue_folder_scan("files".into());
        settle(&mut work);
        assert!(!fresh(&work));
        event(FolderRootWatchEventKind::Online);
        service.queue_folder_check("files".into(), None);
        settle(&mut work);
        assert!(fresh(&work));

        // A watcher that ends without a signal does not count.
        let (ready, registered) = std::sync::mpsc::channel::<()>();
        service.await_folder_watcher("files".into(), registered);
        drop(ready);
        settle(&mut work);
        assert!(!fresh(&work));
        drop(dir);
    }

    #[test]
    fn late_watcher_registration_after_the_fallback_scan_requests_reconciliation() {
        let (_dir, service) = location();
        let (ready, registered) = std::sync::mpsc::channel();
        service.await_folder_watcher("files".into(), registered);
        let now = Instant::now() + Duration::from_secs(20);
        assert!(!service.waiting_for_watcher("files", now));
        ready.send(()).unwrap();
        service.poll_registrations();
        assert_eq!(service.pending_checks.borrow().get("files"), Some(&None));
    }

    #[test]
    fn foreground_queries_defer_bulk_work_but_do_not_starve_it() {
        let (_dir, service) = location();
        let mut work = Work::new(&service).unwrap();
        let now = Instant::now();
        assert!(work.defer_for_search(true, now));
        assert!(!work.defer_for_search(true, now + Duration::from_secs(1)));
        assert!(!work.defer_for_search(false, now));
        assert!(work.defer_for_search(true, now));
    }
    #[test]
    fn exclusion_edits_wait_for_a_patch_or_removal_elsewhere() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("settings");
        let service = ServiceCore::with_folder_root_config_file(
            ServiceState::ready(SnapshotGeneration::new(1), vec![], vec![]),
            ServiceLimits::default(),
            &config,
        )
        .unwrap();
        service.set_shutdown_policy(ShutdownPolicy::RequireOwnerSid("owner".into()));
        for id in ["a", "b"] {
            let path = dir.path().join(id);
            fs::create_dir(&path).unwrap();
            fs::write(path.join("first.txt"), "first").unwrap();
            service.handle_request(
                ClientIdentity::service(),
                IpcRequest::FolderRootAdd {
                    id: id.into(),
                    path: path.to_string_lossy().into_owned(),
                },
            );
            service.run_update(id, IndexAction::Reconcile);
        }
        let mut work = Work::new(&service).unwrap();
        let mut sequence = 0;
        let mut dispatch = |work: &mut Work, request| {
            sequence += 1;
            let name = NamedPipeName::new(format!(
                "ffinder-edit-test-{}-{sequence}",
                std::process::id()
            ))
            .unwrap();
            let pipe = PipeHandle::create_server(&name).unwrap();
            let client = PipeHandle::connect_client(&name).unwrap();
            pipe.connect().unwrap();
            let reply = Reply {
                pipe,
                version: CURRENT_PROTOCOL_VERSION,
                search_offset: 0,
                id: RequestId::new(1),
            };
            work.dispatch(
                &service,
                CapturedClientIdentity {
                    sid: "owner".into(),
                    is_admin: false,
                },
                request,
                reply,
            )
            .unwrap();
            client
        };
        let read = |client: PipeHandle| {
            let bytes = client.read_frame(Duration::from_secs(3)).unwrap();
            IpcEnvelope::decode(&bytes).unwrap()
        };
        let edit = || IpcRequest::FolderExclusions {
            id: "a".into(),
            exclusions: Some(vec!["*.txt".into()]),
        };
        for kind in [ScanKind::Paths, ScanKind::Remove] {
            let removal = if kind == ScanKind::Remove {
                Some(dispatch(
                    &mut work,
                    IpcRequest::FolderRootRemove { id: "b".into() },
                ))
            } else {
                let path = dir.path().join("b/second.txt");
                fs::write(&path, "second").unwrap();
                service.queue_folder_paths("b", [(path, true)]);
                None
            };
            work.poll(&service);
            assert_eq!(work.scan.as_ref().unwrap().kind, kind);
            let generation = *service.generation.borrow();
            let settings = fs::read(&config).unwrap();
            let response = read(dispatch(&mut work, edit()));
            let IpcPayload::Response(IpcResponse::Error { code, message }) = response.payload()
            else {
                panic!("expected retry, got {response:?}");
            };
            assert_eq!(*code, IpcErrorCode::AlreadyExists);
            assert!(message.contains("try again"));
            assert_eq!(*service.generation.borrow(), generation);
            assert_eq!(fs::read(&config).unwrap(), settings);
            let deadline = Instant::now() + Duration::from_secs(5);
            while work.running() {
                assert!(Instant::now() < deadline);
                work.poll(&service);
                assert!(work.scan.as_ref().is_none_or(|scan| scan.kind == kind));
                thread::yield_now();
            }
            assert!(service.pending_scans.borrow().is_empty());
            if let Some(client) = removal {
                assert!(
                    matches!(read(client).payload(), IpcPayload::Response(IpcResponse::FolderRootRemoved{id}) if id=="b")
                );
            } else {
                assert_eq!(
                    service.query_engine.borrow().as_ref().unwrap().file_count(),
                    3
                );
            }
        }
        assert!(matches!(
            read(dispatch(&mut work, edit())).payload(),
            IpcPayload::Response(IpcResponse::FolderExclusions { .. })
        ));
        assert_eq!(service.pending_scans.borrow().front().unwrap(), "a");
    }

    #[test]
    fn remove_dispatch_keeps_the_current_generation_until_the_worker_finishes() {
        let service = ServiceCore::new(ServiceState::ready(
            SnapshotGeneration::new(1),
            vec![],
            vec![],
        ));
        service.handle_request(
            ClientIdentity::service(),
            IpcRequest::FolderRootAdd {
                id: "files".into(),
                path: "C:/sample".into(),
            },
        );
        let mut work = Work::new(&service).unwrap();
        let name =
            NamedPipeName::new(format!("ffinder-worker-test-{}", std::process::id())).unwrap();
        let reply = Reply {
            pipe: PipeHandle::create_server(&name).unwrap(),
            version: CURRENT_PROTOCOL_VERSION,
            search_offset: 0,
            id: RequestId::new(1),
        };
        let client = CapturedClientIdentity {
            sid: "test".into(),
            is_admin: false,
        };
        let _ = work.dispatch(
            &service,
            client,
            IpcRequest::FolderRootRemove { id: "files".into() },
            reply,
        );
        assert!(service.folder_root_paths().contains_key("files"));
        work.poll(&service);
        assert!(work.running());
        let deadline = Instant::now() + Duration::from_secs(3);
        while work.running() {
            assert!(Instant::now() < deadline);
            work.poll(&service);
            thread::yield_now();
        }
        assert!(service.folder_root_paths().is_empty());
    }

    #[test]
    fn a_busy_journal_is_saved_before_it_forgets() {
        let mut last = FullScan {
            state: SavedState {
                journal: Some((1, 5_000_000)),
                scanned_at: 0,
                partial: false,
            },
            status: None,
            saved: Instant::now(),
            saved_at: 5_000_000,
            restored: false,
        };
        assert!(!last.must_save());
        last.state.journal = Some((1, 5_000_000 + SAVE_JOURNAL_BYTES));
        assert!(last.must_save());
        last.state.journal = None;
        assert!(!last.must_save());
    }

    #[test]
    fn a_scan_for_a_doubtful_change_waits_and_other_changes_go_through() {
        let dir = tempfile::tempdir().unwrap();
        let service = ServiceCore::new(ServiceState::ready(
            SnapshotGeneration::new(1),
            vec![],
            vec![],
        ));
        std::fs::write(dir.path().join("a.txt"), "a").unwrap();
        service.handle_request(
            ClientIdentity::service(),
            IpcRequest::FolderRootAdd {
                id: "files".into(),
                path: dir.path().to_string_lossy().into_owned(),
            },
        );
        let mut work = Work::new(&service).unwrap();
        let settle = |work: &mut Work| {
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                work.patch_after.clear();
                // As on a drive without a change journal.
                for last in work.full_scans.values_mut() {
                    last.state.journal = None;
                }
                work.poll(&service);
                if !work.running() {
                    break;
                }
                assert!(Instant::now() < deadline);
                thread::yield_now();
            }
        };
        let rows = || {
            let engine = service.query_engine.borrow();
            engine
                .as_ref()
                .map_or(0, |engine| engine.documents().count())
        };
        service.queue_folder_scan("files".into());
        settle(&mut work);
        assert_eq!(rows(), 1);
        let later = Instant::now() + Duration::from_secs(60);
        work.scan_after.insert("files".into(), later);

        std::fs::write(dir.path().join("b.txt"), "b").unwrap();
        service.queue_folder_paths("files", [(dir.path().join("SHORT~1"), true)]);
        settle(&mut work);
        assert!(work.postponed.contains("files"));
        assert_eq!(rows(), 1);
        service.queue_folder_paths("files", [(dir.path().join("b.txt"), true)]);
        settle(&mut work);
        assert_eq!(rows(), 2);

        std::fs::write(dir.path().join("c.txt"), "c").unwrap();
        work.scan_after.insert("files".into(), Instant::now());
        settle(&mut work);
        assert_eq!(rows(), 3);
        assert!(work.postponed.is_empty());

        // A scan that something else requested meanwhile does not wait.
        let later = Instant::now() + Duration::from_secs(60);
        work.scan_after.insert("files".into(), later);
        std::fs::write(dir.path().join("d.txt"), "d").unwrap();
        service.queue_folder_paths("files", [(dir.path().join("SHORT~1"), true)]);
        work.poll(&service);
        assert!(
            work.scan
                .as_ref()
                .is_some_and(|scan| scan.kind == ScanKind::Paths)
        );
        service.queue_folder_scan("files".into());
        settle(&mut work);
        assert_eq!(rows(), 4);

        // A failed scan is not repeated for the next doubtful change.
        std::fs::remove_dir_all(dir.path()).unwrap();
        service.queue_folder_scan("files".into());
        settle(&mut work);
        service.queue_folder_paths("files", [(dir.path().join("SHORT~1"), true)]);
        settle(&mut work);
        settle(&mut work);
        assert!(work.postponed.contains("files"));
    }

    #[test]
    fn changed_paths_wait_after_a_recheck_and_a_doubtful_one_asks_the_journal() {
        let dir = tempfile::tempdir().unwrap();
        if journal_position(dir.path()).is_none() {
            eprintln!("skipped: this volume has no change journal");
            return;
        }
        std::fs::write(dir.path().join("0.txt"), "0").unwrap();
        let service = ServiceCore::new(ServiceState::ready(
            SnapshotGeneration::new(1),
            vec![],
            vec![],
        ));
        service.handle_request(
            ClientIdentity::service(),
            IpcRequest::FolderRootAdd {
                id: "files".into(),
                path: dir.path().to_string_lossy().into_owned(),
            },
        );
        let mut work = Work::new(&service).unwrap();
        // Finishes the running scan and starts the next one, if any.
        let step = |work: &mut Work| {
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                work.poll(&service);
                if let Some(scan) = &work.scan {
                    while !scan.worker.is_finished() {
                        assert!(Instant::now() < deadline);
                        thread::yield_now();
                    }
                    return Some(scan.kind);
                }
                work.retiring.as_ref()?;
                assert!(Instant::now() < deadline);
                thread::yield_now();
            }
        };
        let rows = || {
            let engine = service.query_engine.borrow();
            engine.as_ref().unwrap().documents().count()
        };
        service.queue_folder_scan("files".into());
        assert_eq!(step(&mut work), Some(ScanKind::Full));
        assert_eq!(step(&mut work), None);

        std::fs::write(dir.path().join("a.txt"), "a").unwrap();
        service.queue_folder_paths("files", [(dir.path().join("SHORT~1"), true)]);
        assert_eq!(step(&mut work), Some(ScanKind::Paths));
        assert_eq!(step(&mut work), Some(ScanKind::Journal));
        assert_eq!(step(&mut work), None);
        assert_eq!(rows(), 2);
        assert!(work.patch_after.contains_key("files"));

        let later = Instant::now() + Duration::from_secs(60);
        work.patch_after.insert("files".into(), later);
        std::fs::write(dir.path().join("b.txt"), "b").unwrap();
        service.queue_folder_paths("files", [(dir.path().join("b.txt"), true)]);
        assert_eq!(step(&mut work), None);
        assert_eq!(rows(), 2);
        work.patch_after.insert("files".into(), Instant::now());
        assert_eq!(step(&mut work), Some(ScanKind::Paths));
        assert_eq!(step(&mut work), None);
        assert_eq!(rows(), 3);

        // Without the journal, the next full scan waits its turn.
        work.scan_after.insert("files".into(), later);
        work.full_scans.get_mut("files").unwrap().state.journal = Some((1, 1));
        service.queue_folder_check("files".into(), None);
        assert_eq!(step(&mut work), Some(ScanKind::Journal));
        assert_eq!(step(&mut work), None);
        assert!(work.postponed.contains("files"));
    }

    #[test]
    fn one_poll_after_the_search_event_collects_the_finished_search() {
        let service = ServiceCore::new(ServiceState::ready(
            SnapshotGeneration::new(1),
            vec![],
            vec![],
        ));
        let mut work = Work::new(&service).unwrap();
        for round in 0..200 {
            let name = NamedPipeName::new(format!(
                "ffinder-search-event-{}-{round}",
                std::process::id()
            ))
            .unwrap();
            let reply = Reply {
                pipe: PipeHandle::create_server(&name).unwrap(),
                version: CURRENT_PROTOCOL_VERSION,
                search_offset: 0,
                id: RequestId::new(1),
            };
            let client = CapturedClientIdentity {
                sid: "test".into(),
                is_admin: false,
            };
            let request = IpcRequest::Search(SearchRequest {
                query: "report".into(),
                page: PageSpec {
                    offset: 0,
                    limit: 1,
                },
                cancellation_id: None,
                sort: None,
                preferred: Vec::new(),
            });
            work.dispatch(&service, client, request, reply).unwrap();
            assert!(work.running());
            // SAFETY: the event is owned by `work` for the whole wait.
            let wait = unsafe { pipe_sys::WaitForSingleObject(work.search_done.raw, 5_000) };
            assert_eq!(wait, pipe_sys::WAIT_OBJECT_0);
            work.poll(&service);
            assert!(!work.running());
        }
    }

    #[test]
    fn a_restart_reads_the_journal_instead_of_scanning_a_partly_readable_folder() {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("root");
        // The scanner stops at 64 levels, so this folder is never complete.
        std::fs::create_dir_all(root.join("a/".repeat(70))).unwrap();
        std::fs::write(root.join("old.txt"), "old").unwrap();
        if journal_position(&root).is_none() {
            eprintln!("skipped: this volume has no change journal");
            return;
        }
        let config = base.path().join("settings");
        ffinder_index_store::folder_cache::FolderCache::beside(&config)
            .enable()
            .unwrap();
        let open = || {
            let service = ServiceCore::with_folder_root_config_file(
                ServiceState::ready(SnapshotGeneration::new(1), vec![], vec![]),
                ServiceLimits::default(),
                config.clone(),
            )
            .unwrap();
            service.queue_folder_scan("files".into());
            let work = Work::new(&service).unwrap();
            (service, work)
        };
        // Finishes the running scan and starts the next one, if any.
        let step = |service: &ServiceCore, work: &mut Work| {
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                work.poll(service);
                if let Some(scan) = &work.scan {
                    while !scan.worker.is_finished() {
                        assert!(Instant::now() < deadline);
                        thread::yield_now();
                    }
                    return Some(scan.kind);
                }
                work.retiring.as_ref()?;
                assert!(Instant::now() < deadline);
                thread::yield_now();
            }
        };
        let names = |service: &ServiceCore| {
            let engine = service.query_engine.borrow();
            let mut names: Vec<_> = engine
                .iter()
                .flat_map(|engine| engine.documents())
                .filter_map(|row| Some(row.path().rsplit_once('/')?.1.to_owned()))
                .filter(|name| name.ends_with(".txt"))
                .collect();
            names.sort();
            names
        };
        let detail = |service: &ServiceCore| {
            let roots = service.folder_roots.borrow();
            roots[0].detail.clone().unwrap()
        };

        let (service, _) = open();
        service.handle_request(
            ClientIdentity::service(),
            IpcRequest::FolderRootAdd {
                id: "files".into(),
                path: root.to_string_lossy().into_owned(),
            },
        );
        drop(service);
        let (service, mut work) = open();
        assert_eq!(step(&service, &mut work), Some(ScanKind::Restore));
        assert_eq!(step(&service, &mut work), Some(ScanKind::Full));
        step(&service, &mut work);
        assert_eq!(names(&service), ["old.txt"]);
        assert!(detail(&service).contains("partial coverage"));
        // It never gets better than this, so it must not look unfinished.
        assert_eq!(scan_notice(&work.reported_roots(&service)), None);
        let scanned_at = work.full_scans["files"].state.scanned_at;
        drop((service, work));

        // The second restart starts from the update that the first one saved.
        let mut expected = vec!["old.txt".to_owned()];
        for name in ["new1.txt", "new2.txt"] {
            std::fs::write(root.join(name), "new").unwrap();
            let (service, mut work) = open();
            assert_eq!(step(&service, &mut work), Some(ScanKind::Restore));
            assert_eq!(step(&service, &mut work), Some(ScanKind::Journal));
            assert!(detail(&service).contains("cached"));
            assert_eq!(names(&service), expected);
            expected.push(name.into());
            expected.sort();
            while step(&service, &mut work).is_some() {}
            assert_eq!(names(&service), expected);
            assert!(detail(&service).contains("partial coverage"));
            assert!(service.pending_scans.borrow().is_empty());
            let last = &work.full_scans["files"];
            assert_eq!(last.state.scanned_at, scanned_at);
            assert!(!last.restored);
        }

        // A position that the journal does not know leads to a full scan.
        let (service, mut work) = open();
        assert_eq!(step(&service, &mut work), Some(ScanKind::Restore));
        while step(&service, &mut work).is_some() {}
        work.full_scans.get_mut("files").unwrap().state.journal = Some((1, 1));
        service.queue_folder_check("files".into(), None);
        work.scan_after.clear();
        assert_eq!(step(&service, &mut work), Some(ScanKind::Journal));
        assert_eq!(step(&service, &mut work), Some(ScanKind::Full));
    }
}
