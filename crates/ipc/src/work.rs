//! Bounded long-running requests for the interruptible server. Pipe handles
//! and mutable service state stay on the serving thread.
use super::*;
use indexing::{IndexAction, Publication};
use std::thread::JoinHandle;

pub(super) const MAX_PENDING_CLIENTS: usize = 4;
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

struct Search {
    id: Option<String>,
    token: Arc<CancellationToken>,
    worker: JoinHandle<IpcResponse>,
    reply: Reply,
    cancelled: bool,
}

struct Scan {
    preview: Option<indexing::LivePreview>,
    id: String,
    started: Instant,
    stop: Arc<FolderScanCancellation>,
    worker: JoinHandle<Result<Publication, IpcResponse>>,
    reply: Option<Reply>,
}

pub(super) struct Work {
    searches: Vec<Search>,
    scan: Option<Scan>,
    retiring: Option<JoinHandle<()>>,
    waiting: BTreeMap<String, (IndexAction, Reply)>,
    history: health::History,
    restore: std::collections::BTreeSet<String>,
}

fn busy() -> IpcResponse {
    IpcResponse::Error {
        code: IpcErrorCode::RequestTooLarge,
        message: "concurrent request limit reached; retry shortly".into(),
    }
}

impl Work {
    pub fn new(service: &ServiceCore) -> Self {
        Self {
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
        }
    }
    pub fn running(&self) -> bool {
        self.scan.is_some() || self.retiring.is_some() || !self.searches.is_empty()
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
                let mut roots = service.folder_roots.borrow().clone();
                for root in &mut roots {
                    let detail = root.detail.get_or_insert_with(String::new);
                    if self.scan.as_ref().is_some_and(|s| s.id == root.id) {
                        detail.push_str(" | scanning");
                    }
                    if service.pending_scans.borrow().contains(&root.id) {
                        detail.push_str(" | scan queued");
                    }
                    if let Some(record) = self.history.records.get(&root.id)
                        && let Some(at) = chrono::DateTime::from_timestamp(record.at as i64, 0)
                    {
                        detail.push_str(&format!(
                            " | last complete scan {} UTC, {} {} in {}ms",
                            at.format("%Y-%m-%d %H:%M:%S"),
                            record.count,
                            if record.count == 1 {
                                "entry"
                            } else {
                                "entries"
                            },
                            record.millis
                        ));
                    }
                    if service
                        .folder_root_config
                        .as_ref()
                        .is_some_and(|c| c.borrow().cache_error)
                    {
                        detail.push_str(" | Cache recovery failed. Inspect the cache directory before removing folders.");
                    }
                    if self.history.unavailable {
                        detail.push_str(" | saved scan history unavailable");
                    }
                }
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
                job.scanning = self.scan.is_some() || !service.pending_scans.borrow().is_empty();
                job.preview = self.scan.as_ref().and_then(|s| s.preview.clone());
                let token = Arc::new(CancellationToken::new());
                let cancel = Arc::clone(&token);
                let Ok(worker) = thread::Builder::new().spawn(move || job.run(&cancel)) else {
                    return reply.send(busy());
                };
                self.searches.push(Search {
                    id,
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

    pub fn poll(&mut self, service: &ServiceCore) {
        while let Some(index) = self.searches.iter().position(|s| s.worker.is_finished()) {
            let search = self.searches.swap_remove(index);
            let result = search.worker.join().unwrap_or_else(|_| cancelled_search());
            let _ = search.reply.send(if search.cancelled {
                cancelled_search()
            } else {
                result
            });
        }
        if self.scan.as_ref().is_some_and(|s| s.worker.is_finished()) {
            let scan = self.scan.take().unwrap();
            let result = scan.worker.join().unwrap_or_else(|_| {
                Err(IpcResponse::Error {
                    code: IpcErrorCode::PermissionDenied,
                    message: "scan worker failed".into(),
                })
            });
            let complete = result
                .as_ref()
                .is_ok_and(|publication| publication.complete);
            // Keep the old snapshot alive through the swap. Releasing its
            // posting lists here can otherwise stall every connected client.
            let previous = service.query_engine.borrow().clone();
            let response = service.finish_update(&scan.id, result);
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
        let Some(id) = service.pending_scans.borrow_mut().pop_front() else {
            return;
        };
        let restoring = self.restore.remove(&id);
        let (action, reply) = match self.waiting.remove(&id) {
            None if restoring => (IndexAction::Restore, None),
            Some((action, reply)) => (action, Some(reply)),
            None => (IndexAction::Reconcile, None),
        };
        let stop = Arc::new(FolderScanCancellation::new());
        let cancel = Arc::clone(&stop);
        let mut preview = None;
        let result = service.prepare_update(&id, action).and_then(|job| {
            preview = job.preview.clone();
            thread::Builder::new()
                .spawn(move || job.run(&cancel))
                .map_err(|_| busy())
        });
        match result {
            Ok(worker) => {
                self.scan = Some(Scan {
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
        let mut work = Work::new(&service);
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
}
