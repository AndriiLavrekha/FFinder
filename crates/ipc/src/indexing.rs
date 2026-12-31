//! Only the service thread publishes a generation. Workers own the scan and
//! build a complete replacement from an immutable snapshot.
use super::*;
use ffinder_index_store::folder_cache::StagedFolder;
use ffinder_query_engine::{SavedState, snapshot_key};

const RECONCILED: &str = "reconciliation completed; stale until watcher baseline is active";
const REBUILT: &str = "recursive scan completed; stale until reconciliation";
const PARTIAL: &str =
    "partial coverage: some entries were inaccessible or a scan limit was reached";

pub(super) fn unix_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |time| time.as_secs())
}

/// The time since the scan. A clock that was set back counts as a long time.
pub(super) fn scan_age(state: &SavedState) -> Duration {
    unix_seconds()
        .checked_sub(state.scanned_at)
        .map_or(Duration::MAX, Duration::from_secs)
}

/// The status of a restored folder once the journal has been read.
pub(super) fn checked_status(mut status: FolderRootStatus, state: &SavedState) -> FolderRootStatus {
    status.detail = Some(if state.partial { PARTIAL } else { RECONCILED }.into());
    status
}

fn saved_position(position: JournalPosition) -> (u64, i64) {
    (position.journal_id, position.usn)
}

/// A file that waits for publication.
pub(super) struct Saved {
    pub file: StagedFolder,
    /// The key of a complete snapshot, `None` for an update.
    pub main: Option<u64>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum IndexAction {
    Restore,
    Reconcile,
    Rebuild,
    Remove,
    /// Recheck single paths instead of walking the folder.
    Patch,
}

/// Changed paths held per folder before the deepest ones are grouped.
pub const MAX_PENDING_PATHS: usize = 8 * 1024;

/// Replaces the deepest paths with the folders that contain them. Returns
/// `false` when that would mean the whole root.
fn group_deepest(paths: &mut ChangedPaths, root: &Path) -> bool {
    while paths.len() > MAX_PENDING_PATHS / 2 {
        let depth = |path: &Path| path.components().count();
        let deepest = paths.keys().map(|path| depth(path)).max().unwrap_or(0);
        let grouped: Vec<_> = paths
            .keys()
            .filter(|path| depth(path) == deepest)
            .cloned()
            .collect();
        for path in grouped {
            paths.remove(&path);
            match path.parent() {
                Some(folder) if folder != root && folder.starts_with(root) => {
                    paths.insert(folder.to_owned(), true);
                }
                _ => return false,
            }
        }
    }
    true
}

/// Bounded, memory-only preview for the first scan. Never replace a
/// published index with an incomplete traversal.
#[derive(Default)]
pub(super) struct Preview {
    pub count: usize,
    pub first: Vec<SearchDocument>,
}

impl Preview {
    fn observe(&mut self, doc: &SearchDocument) {
        self.count += 1;
        if self.first.len() == FILE_PAGE_SIZE
            && self
                .first
                .last()
                .is_some_and(|last| last.path_order() <= doc.path_order())
        {
            return;
        }
        let at = self
            .first
            .partition_point(|prev| prev.path_order() <= doc.path_order());
        self.first.insert(at, doc.clone());
        self.first.truncate(FILE_PAGE_SIZE);
    }
}

pub(super) type LivePreview = Arc<std::sync::Mutex<Preview>>;

pub(super) struct IndexJob {
    pub paths: ChangedPaths,
    /// Read the changes since this position instead of using `paths`.
    pub since: Option<SavedState>,
    /// Save the result of a journal check.
    pub save: bool,
    pub preview: Option<LivePreview>,
    config: FolderRootConfig,
    cache: Option<ffinder_index_store::folder_cache::FolderCache>,
    previous: Option<Arc<QueryEngine>>,
    persisted: bool,
    generation: SnapshotGeneration,
    action: IndexAction,
}

pub(super) struct Publication {
    staged: Option<io::Result<Saved>>,
    pub(super) complete: bool,
    /// Everything up to its journal position is included.
    pub(super) state: SavedState,
    root: Option<FolderRootStatus>,
    generation: SnapshotGeneration,
    engine: QueryEngine,
    indexed_entries: usize,
    action: IndexAction,
}

impl IndexJob {
    fn cache_identity(&self) -> String {
        let mut store = FolderRootConfigStore::new();
        store.add(self.config.clone()).expect("single valid root");
        let mut identity = store.to_text();
        if cfg!(windows) && !self.config.exclude_rules().is_empty() {
            identity.push_str("case-folded exclusions v1");
        }
        identity
    }

    fn restore(&self) -> Option<Publication> {
        let id = self.config.id().as_str();
        let data = self
            .cache
            .as_ref()?
            .open_snapshot(id, ffinder_query_engine::MAX_FOLDER_SNAPSHOT_BYTES)
            .ok()?;
        let max_entries = FolderScanOptions::default().max_entries;
        let (mut engine, mut state) = self.previous.as_ref()?.restore_folder_from(
            self.generation,
            id,
            self.config.root_path(),
            &self.cache_identity(),
            data,
            max_entries,
        )?;
        // Without a usable update, the journal is read from further back.
        let limit = ffinder_query_engine::MAX_FOLDER_SNAPSHOT_BYTES;
        if let Ok(update) = self.cache.as_ref()?.open_update(id, limit)
            && let Some(updated) = engine.restore_update_from(
                id,
                self.config.root_path(),
                &self.cache_identity(),
                update,
                max_entries,
            )
        {
            (engine, state) = updated;
        }
        let count = engine.folder_row_count(id)?;
        Some(Publication {
            staged: None,
            complete: false,
            state,
            root: Some(FolderRootStatus::stale(
                id,
                self.config.root_path().to_string_lossy(),
                "Showing cached results while checking for changes.",
            )),
            generation: self.generation,
            engine,
            indexed_entries: count,
            action: IndexAction::Restore,
        })
    }

    /// `None` asks for a full scan.
    fn patch(&self, stop: &FolderScanCancellation) -> Option<Publication> {
        let id = self.config.id().as_str();
        let options = FolderScanOptions::default();
        let previous = self.previous.as_ref()?;
        let cache = self.cache.as_ref().map(|cache| cache.directory());
        let mut state = self.since.unwrap_or_default();
        let checks = if let Some((journal_id, usn)) = state.journal {
            let since = JournalPosition { journal_id, usn };
            let changes = changes_since(self.config.root_path(), since)?;
            state.journal = Some(saved_position(changes.position));
            let (parents, moved) = (&changes.parents, &changes.moved);
            recheck_folders(&self.config, &options, stop, cache, parents, moved)?
        } else {
            recheck_paths(&self.config, &options, stop, cache, &self.paths)?
        };
        let engine = match previous.patch_folder(self.generation, id, checks, options.max_entries) {
            FolderPatch::Unchanged => QueryEngine::clone(previous),
            FolderPatch::Updated(engine) if engine.within_update_budget() => engine,
            _ => return None,
        };
        let (engine, staged) = if self.save {
            self.save(engine, &state)
        } else {
            (engine, None)
        };
        Some(Publication {
            staged,
            complete: false,
            state,
            root: None,
            generation: self.generation,
            indexed_entries: engine.folder_row_count(id).unwrap_or(0),
            engine,
            action: IndexAction::Patch,
        })
    }

    /// Writes only the changes if the main rows are already saved.
    fn save(
        &self,
        mut engine: QueryEngine,
        state: &SavedState,
    ) -> (QueryEngine, Option<io::Result<Saved>>) {
        let Some(cache) = &self.cache else {
            return (engine, None);
        };
        let id = self.config.id().as_str();
        let config = self.cache_identity();
        let too_large = || io::Error::from(io::ErrorKind::FileTooLarge);
        let staged = if self.persisted && engine.is_saved(id) {
            engine
                .encode_update(id, &config, state)
                .ok_or_else(too_large)
                .and_then(|bytes| cache.stage_update(id, &bytes))
                .map(|file| Saved { file, main: None })
        } else {
            engine = engine.merge_folder(self.generation, id);
            engine
                .encode_folder(id, &config, state)
                .ok_or_else(too_large)
                .and_then(|bytes| {
                    Ok(Saved {
                        main: snapshot_key(&bytes),
                        file: cache.stage(id, &bytes)?,
                    })
                })
        };
        (engine, Some(staged))
    }

    pub(super) fn run(self, stop: &FolderScanCancellation) -> Result<Publication, IpcResponse> {
        if self.action == IndexAction::Restore {
            return self.restore().ok_or_else(|| IpcResponse::Error {
                code: IpcErrorCode::NotFound,
                message: "No valid cached index; scan queued.".into(),
            });
        }
        if self.action == IndexAction::Patch {
            // `finish_update` turns NotFound into a queued full scan.
            return self.patch(stop).ok_or_else(|| IpcResponse::Error {
                code: IpcErrorCode::NotFound,
                message: "Changes need a full folder scan.".into(),
            });
        }
        let mut documents = FolderRows::default();
        let mut publication_root = None;
        let mut indexed_entries = 0;
        let mut complete = false;
        let mut offline = false;
        let mut state = SavedState {
            scanned_at: unix_seconds(),
            ..Default::default()
        };
        if self.action != IndexAction::Remove {
            // Changes during the scan come after this position.
            state.journal = journal_position(self.config.root_path()).map(saved_position);
            let remaining = self
                .previous
                .as_ref()
                .map_or(ffinder_query_engine::INDEX_BYTES_BUDGET, |engine| {
                    engine.available_budget(self.config.id().as_str())
                });
            let report = scan_folder_root_observed(
                &self.config,
                &FolderScanOptions::default(),
                stop,
                remaining,
                self.cache.as_ref().map(|cache| cache.directory()),
                &mut |doc| {
                    if let Some(preview) = &self.preview
                        && let Ok(mut view) = preview.lock()
                    {
                        view.observe(doc)
                    }
                },
            )
            .map_err(|_| IpcResponse::Error {
                code: IpcErrorCode::PermissionDenied,
                message: "folder scan failed; previous results retained".into(),
            })?;
            let detail = if self.action == IndexAction::Rebuild {
                REBUILT
            } else {
                RECONCILED
            };
            publication_root = Some(folder_root_status_from_scan_report(
                &report, detail, PARTIAL,
            ));
            indexed_entries = report.documents.len();
            offline = report.state == ScannedFolderRootState::Offline;
            state.partial = report.limit_reached;
            complete = !report.limit_reached && !offline;
            documents = report.documents;
        }
        let id = self.config.id().as_str();
        // A restored partition is provisional until the first live scan.
        // Force regeneration then, even if the cached rows look identical.
        let force = self.action != IndexAction::Reconcile;
        let engine = match &self.previous {
            Some(previous) if force => previous.rebuild_folder(self.generation, id, documents),
            Some(previous) => previous.replace_folder(self.generation, id, documents),
            None => QueryEngine::build(self.generation, Vec::new()).rebuild_folder(
                self.generation,
                id,
                documents,
            ),
        };
        if !engine.within_budget() {
            return Err(IpcResponse::Error {
                code: IpcErrorCode::RequestTooLarge,
                message: "Index memory budget exceeded. Reduce the configured folders.".into(),
            });
        }
        // An unchanged folder still gets its new journal position.
        let (engine, staged) = if !offline
            && indexed_entries > 0
            && (!self.persisted
                || state.journal.is_some()
                || engine.generation() == self.generation)
        {
            self.save(engine, &state)
        } else {
            (engine, None)
        };
        Ok(Publication {
            staged,
            complete,
            state,
            root: publication_root,
            generation: self.generation,
            indexed_entries,
            action: self.action,
            engine,
        })
    }
}

pub(super) struct Registration {
    registered: std::sync::mpsc::Receiver<()>,
    deadline: std::time::Instant,
    fallback: bool,
}

impl ServiceCore {
    pub fn await_folder_watcher(&self, id: String, registered: std::sync::mpsc::Receiver<()>) {
        self.watched.borrow_mut().remove(&id);
        self.registrations.borrow_mut().insert(
            id,
            Registration {
                registered,
                deadline: std::time::Instant::now() + Duration::from_secs(1),
                fallback: false,
            },
        );
    }

    pub(super) fn poll_registrations(&self) {
        self.registrations.borrow_mut().retain(|id, registration| {
            let result = registration.registered.try_recv();
            if result.is_ok() {
                self.watched.borrow_mut().insert(id.clone());
            }
            match result {
                Ok(()) if !registration.fallback => false,
                Err(std::sync::mpsc::TryRecvError::Empty) => true,
                _ => {
                    if self.folder_root_config_for_id(id).is_some() {
                        self.queue_folder_check(id.clone(), None);
                    }
                    false
                }
            }
        });
    }

    /// Whether the last scan was complete, a watcher reports later changes and
    /// none of them is known to be missing. Changed paths that wait for their
    /// recheck do not count, because a drive in use always has some.
    pub(super) fn is_current(&self, root: &FolderRootStatus) -> bool {
        let id = &root.id;
        root.detail
            .as_deref()
            .and_then(|detail| detail.split(" | ").next())
            .is_some_and(|scan| scan == RECONCILED || scan == REBUILT)
            && self.watched.borrow().contains(id)
            && !self.pending_scans.borrow().contains(id)
            && self.pending_checks.borrow().get(id) != Some(&None)
    }

    pub(super) fn waiting_for_watcher(&self, id: &str, now: std::time::Instant) -> bool {
        self.registrations
            .borrow_mut()
            .get_mut(id)
            .is_some_and(|registration| {
                registration.fallback |= now >= registration.deadline;
                !registration.fallback
            })
    }

    /// Coalesce duplicate notifications without losing a follow-up scan for
    /// edits observed during a running scan.
    pub fn queue_folder_scan(&self, id: String) {
        let mut queue = self.pending_scans.borrow_mut();
        if !queue.contains(&id) {
            queue.push_back(id);
        }
    }

    /// Queue a routine check for changes that the watcher did not report. A
    /// full scan is only needed when the change journal cannot tell. Without a
    /// journal, a full scan younger than `full_scan_age` is good enough.
    /// `None` means that changes were missed for certain.
    pub fn queue_folder_check(&self, id: String, full_scan_age: Option<Duration>) {
        let mut checks = self.pending_checks.borrow_mut();
        let age = checks.entry(id).or_insert(full_scan_age);
        *age = (*age).min(full_scan_age);
    }

    /// Queue changed paths for a recheck. A queued scan already covers them.
    pub fn queue_folder_paths(&self, id: &str, paths: impl IntoIterator<Item = (PathBuf, bool)>) {
        if self
            .pending_scans
            .borrow()
            .iter()
            .any(|queued| queued == id)
        {
            return;
        }
        let mut pending = self.pending_paths.borrow_mut();
        let queued = pending.entry(id.to_owned()).or_default();
        let mut grouped = false;
        for (path, moved) in paths {
            if grouped
                && path
                    .ancestors()
                    .skip(1)
                    .any(|folder| queued.get(folder) == Some(&true))
            {
                continue;
            }
            *queued.entry(path).or_default() |= moved;
            if queued.len() > MAX_PENDING_PATHS {
                grouped = self
                    .folder_root_config_for_id(id)
                    .is_some_and(|config| group_deepest(queued, config.root_path()));
                if !grouped {
                    pending.remove(id);
                    self.queue_folder_scan(id.to_owned());
                    return;
                }
            }
        }
    }

    pub(super) fn following_generation(&self) -> SnapshotGeneration {
        SnapshotGeneration::new(
            self.generation
                .borrow()
                .map_or(1, |g| g.get().saturating_add(1)),
        )
    }

    pub(super) fn prepare_update(
        &self,
        id: &str,
        action: IndexAction,
    ) -> Result<IndexJob, IpcResponse> {
        let config = self
            .folder_root_config_for_id(id)
            .ok_or_else(|| IpcResponse::Error {
                code: IpcErrorCode::NotFound,
                message: "folder root id was not found".into(),
            })?;
        if action != IndexAction::Remove
            && !ffinder_core_model::is_absolute_filesystem_path(config.root_path())
        {
            return Err(IpcResponse::Error {
                code: IpcErrorCode::InvalidQuery,
                message: "The saved folder path is not absolute. Remove and add the folder again."
                    .into(),
            });
        }
        Ok(IndexJob {
            paths: ChangedPaths::new(),
            since: None,
            save: false,
            preview: (matches!(action, IndexAction::Rebuild | IndexAction::Reconcile)
                && self
                    .query_engine
                    .borrow()
                    .as_ref()
                    .is_some_and(|engine| engine.file_count() == 0))
            .then(LivePreview::default),
            persisted: self
                .folder_root_config
                .as_ref()
                .is_some_and(|cfg| cfg.borrow().persisted.contains(id)),
            cache: self
                .folder_root_config
                .as_ref()
                .and_then(|config| config.borrow().cache.clone()),
            config,
            previous: self.query_engine.borrow().clone(),
            generation: self.following_generation(),
            action,
        })
    }

    pub(super) fn run_update(&self, id: &str, action: IndexAction) -> IpcResponse {
        if matches!(action, IndexAction::Rebuild | IndexAction::Reconcile)
            && self.paused_at(unix_seconds())
        {
            return controls::paused_error();
        }
        let job = match self.prepare_update(id, action) {
            Ok(job) => job,
            Err(response) => return response,
        };
        self.finish_update(id, job.run(&FolderScanCancellation::new()))
    }

    pub(super) fn finish_update(
        &self,
        id: &str,
        result: Result<Publication, IpcResponse>,
    ) -> IpcResponse {
        let Publication {
            staged,
            state,
            root,
            generation,
            engine,
            indexed_entries,
            action,
            ..
        } = match result {
            Ok(p) => p,
            Err(response) if response.error_code() == Some(IpcErrorCode::NotFound) => {
                // Finish warm restores before walking any uncached roots.
                self.queue_folder_scan(id.to_owned());
                return response;
            }
            Err(response) => {
                if let Some(config) = self.folder_root_config_for_id(id) {
                    self.replace_folder_root_status(FolderRootStatus::stale(
                        id,
                        config.root_path().to_string_lossy(),
                        if response.error_code()==Some(IpcErrorCode::RequestTooLarge){"Memory budget reached. Previous results retained. Reduce the configured folders."}else{"scan failed; previous results retained. Check permissions and retry."},
                    ));
                }
                return response;
            }
        };
        // A removal during the build invalidates the entire snapshot, even
        // when a different root was removed. Never restore its old rows.
        if generation != self.following_generation() || self.folder_root_config_for_id(id).is_none()
        {
            if self.folder_root_config_for_id(id).is_some() {
                self.queue_folder_scan(id.to_owned());
            }
            return IpcResponse::Error {
                code: IpcErrorCode::NotFound,
                message: "index changed during scan; result discarded".into(),
            };
        }
        let changed = engine.generation() == generation;
        let generation = engine.generation();
        if action == IndexAction::Patch {
            // After a failure, the older files are still a valid start.
            if let (Some(Ok(saved)), Some(config)) = (staged, &self.folder_root_config) {
                let _ = config.borrow_mut().publish(id, saved, &engine);
            }
            self.generation.replace(Some(generation));
            self.query_engine.replace(Some(Arc::new(engine)));
            let root = self
                .folder_roots
                .borrow()
                .iter()
                .find(|root| root.id == id)
                .cloned();
            return match root {
                Some(root) => IpcResponse::FolderRootReconciled {
                    root,
                    generation,
                    indexed_entries,
                },
                None => IpcResponse::Error {
                    code: IpcErrorCode::NotFound,
                    message: "folder root id was not found".into(),
                },
            };
        }
        let response = if let Some(mut root) = root {
            if action == IndexAction::Restore {
                if let Some(config) = &self.folder_root_config {
                    config.borrow_mut().persisted.insert(id.to_owned());
                }
                if state.journal.is_some() {
                    self.queue_folder_check(id.to_owned(), None);
                } else {
                    self.queue_folder_scan(id.to_owned());
                }
            } else if let Some(config) = &self.folder_root_config
                && (changed || staged.is_some())
            {
                let mut config = config.borrow_mut();
                if config.cache_error && action == IndexAction::Rebuild {
                    root.detail.get_or_insert_default().push_str(" | snapshot unavailable: cache recovery failed. Check cache permissions and retry cleanup.");
                }
                if let Some(cache) = config.cache.clone() {
                    let saved = staged
                        .map(|result| result.and_then(|file| config.publish(id, file, &engine)));
                    if !matches!(saved, Some(Ok(()))) {
                        config.persisted.remove(id);
                        if saved.is_some() {
                            let detail = match saved {
                                Some(Err(error)) if error.kind() == io::ErrorKind::StorageFull => {
                                    " | snapshot unavailable: disk full. Free space and rebuild this folder."
                                }
                                Some(Err(error)) if error.kind() == io::ErrorKind::FileTooLarge => {
                                    " | snapshot unavailable: exceeds cache size limit. Choose a smaller folder."
                                }
                                _ => " | snapshot unavailable; will retry",
                            };
                            root.detail.get_or_insert_default().push_str(detail);
                        }
                        if cache.discard(id).is_err() {
                            root.detail
                                .get_or_insert_default()
                                .push_str(" | previous cache could not be cleared");
                        }
                    }
                }
            }
            self.replace_folder_root_status(root.clone());
            if action == IndexAction::Rebuild {
                IpcResponse::FolderRootRebuilt {
                    root,
                    generation,
                    indexed_entries,
                }
            } else {
                IpcResponse::FolderRootReconciled {
                    root,
                    generation,
                    indexed_entries,
                }
            }
        } else {
            // Validate and persist first. A failed write must leave the
            // published root list and search generation unchanged.
            let response = self.handle_folder_root_remove(id.to_owned());
            if !matches!(response, IpcResponse::FolderRootRemoved { .. }) {
                return response;
            }
            self.pending_scans
                .borrow_mut()
                .retain(|queued| queued != id);
            response
        };
        self.generation.replace(Some(generation));
        self.query_engine.replace(Some(Arc::new(engine)));
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_scan_cannot_restore_removed_rows_or_overwrite_reused_id() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("old.txt"), b"").unwrap();
        let service = ServiceCore::new(ServiceState::ready(
            SnapshotGeneration::new(1),
            vec![],
            vec![],
        ));
        let send = |req| service.handle_request(ClientIdentity::service(), req);
        let add = |path: &Path| {
            send(IpcRequest::FolderRootAdd {
                id: "files".into(),
                path: path.to_string_lossy().into_owned(),
            })
        };
        add(dir.path());
        let job = service
            .prepare_update("files", IndexAction::Reconcile)
            .unwrap();
        let completed = job.run(&FolderScanCancellation::new());
        send(IpcRequest::FolderRootRemove { id: "files".into() });
        let replacement = tempfile::tempdir().unwrap();
        add(replacement.path());
        assert_eq!(
            service.finish_update("files", completed).error_code(),
            Some(IpcErrorCode::NotFound)
        );
        assert!(
            service
                .query_engine
                .borrow()
                .as_ref()
                .unwrap()
                .documents()
                .next()
                .is_none()
        );
        assert_eq!(service.folder_root_paths()["files"], replacement.path());
    }
}

#[cfg(test)]
mod snapshot_tests {
    use super::*;
    use ffinder_index_store::folder_cache::FolderCache;
    #[test]
    fn forced_rebuild_warns_when_cache_cleanup_is_unavailable() {
        let base = tempfile::tempdir().unwrap();
        let config = base.path().join("settings");
        let cache = FolderCache::beside(&config);
        std::fs::write(cache.policy_path(), "unknown").unwrap();
        let service = ServiceCore::with_folder_root_config_file(
            ServiceState::ready(SnapshotGeneration::new(1), vec![], vec![]),
            ServiceLimits::default(),
            config,
        )
        .unwrap();
        service.handle_request(
            ClientIdentity::service(),
            IpcRequest::FolderRootAdd {
                id: "files".into(),
                path: base.path().to_string_lossy().to_string(),
            },
        );
        let IpcResponse::FolderRootRebuilt { root, .. } =
            service.run_update("files", IndexAction::Rebuild)
        else {
            panic!("live rebuild failed")
        };
        assert!(root.detail.unwrap().contains("cache recovery failed"));
        assert_eq!(std::fs::read(cache.policy_path()).unwrap(), b"unknown");
    }

    #[test]
    fn restart_restores_a_stale_snapshot_then_reconciles_offline_edits() {
        let base = tempfile::tempdir().unwrap();
        let config = base.path().join("settings");
        let root = base.path().join("folder");
        std::fs::create_dir(&root).unwrap();
        let cache = FolderCache::beside(&config);
        cache.enable().unwrap();
        let open = || {
            ServiceCore::with_folder_root_config_file(
                ServiceState::ready(SnapshotGeneration::new(1), vec![], vec![]),
                ServiceLimits::default(),
                config.clone(),
            )
            .unwrap()
        };
        let service = open();
        service.handle_request(
            ClientIdentity::service(),
            IpcRequest::FolderRootAdd {
                id: "files".into(),
                path: root.to_string_lossy().to_string(),
            },
        );
        std::fs::write(root.join("before.txt"), "before").unwrap();
        service.run_update("files", IndexAction::Reconcile);
        drop(service);
        std::fs::rename(root.join("before.txt"), root.join("after.txt")).unwrap();
        let restarted = open();
        let IpcResponse::FolderRootReconciled { root: status, .. } =
            restarted.run_update("files", IndexAction::Restore)
        else {
            panic!("expected restored root")
        };
        assert_eq!(status.freshness, FolderRootFreshness::Stale);
        assert!(status.detail.unwrap().contains("cached"));
        let first = || {
            restarted
                .query_engine
                .borrow()
                .as_ref()
                .unwrap()
                .documents()
                .next()
                .unwrap()
                .path()
                .to_owned()
        };
        assert!(first().ends_with("before.txt"));
        assert!(
            restarted
                .pending_scans
                .borrow()
                .contains(&"files".to_owned())
                || restarted.pending_checks.borrow().contains_key("files")
        );
        restarted.run_update("files", IndexAction::Reconcile);
        assert!(first().ends_with("after.txt"));
        cache
            .stage("files", b"bad snapshot")
            .unwrap()
            .publish()
            .unwrap();
        let recovered = open();
        recovered.run_update("files", IndexAction::Restore);
        assert_eq!(
            recovered.pending_scans.borrow_mut().pop_front().as_deref(),
            Some("files")
        );
        recovered.run_update("files", IndexAction::Reconcile);
        assert!(
            recovered
                .query_engine
                .borrow()
                .as_ref()
                .unwrap()
                .documents()
                .next()
                .unwrap()
                .path()
                .ends_with("after.txt")
        );
        assert!(cache.read("files", 1024 * 1024).unwrap().len() > 12);
        recovered.run_update("files", IndexAction::Remove);
        assert!(cache.read("files", 1024 * 1024).is_err());
    }
}

#[cfg(test)]
mod recovery_tests {
    use super::*;
    use ffinder_index_store::folder_cache::FolderCache;
    fn open(config: &Path) -> ServiceCore {
        ServiceCore::with_folder_root_config_file(
            ServiceState::ready(SnapshotGeneration::new(1), vec![], vec![]),
            ServiceLimits::default(),
            config,
        )
        .unwrap()
    }
    #[test]
    fn first_scan_preview_is_bounded_sorted_and_never_admits_exclusions() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("folder");
        std::fs::create_dir_all(dir.join("skip")).unwrap();
        std::fs::write(dir.join("skip/000.txt"), b"private").unwrap();
        for i in (0..150).rev() {
            std::fs::write(dir.join(format!("file-{i:03}.txt")), b"file").unwrap();
        }
        let service = open(&base.path().join("settings"));
        let IpcResponse::FolderRoots { roots } = service.handle_request(
            ClientIdentity::service(),
            IpcRequest::FolderSetup {
                paths: vec![dir.to_string_lossy().to_string()],
                exclusions: vec!["skip".into()],
            },
        ) else {
            panic!("setup failed")
        };
        let scan = service
            .prepare_update(&roots[0].id, IndexAction::Rebuild)
            .unwrap();
        let preview = scan.preview.clone().unwrap();
        let result = scan.run(&FolderScanCancellation::new());
        assert!(result.is_ok());
        let mut job = service
            .prepare_search(SearchRequest {
                query: "".into(),
                page: PageSpec {
                    offset: 0,
                    limit: 100,
                },
                cancellation_id: None,
                sort: None,
                preferred: Vec::new(),
            })
            .unwrap();
        job.preview = Some(preview);
        let IpcResponse::FilePage {
            rows,
            total,
            scanning,
            preview,
            ..
        } = job.run(&CancellationToken::new())
        else {
            panic!("no preview")
        };
        assert!(scanning && preview);
        assert_eq!(total, 150);
        assert_eq!(rows.len(), 100);
        for (i, row) in rows.iter().enumerate() {
            assert!(row.path().ends_with(&format!("file-{i:03}.txt")));
        }
        assert_eq!(
            service.query_engine.borrow().as_ref().unwrap().file_count(),
            0
        );
    }

    fn setup() -> (tempfile::TempDir, FolderCache, ServiceCore) {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("settings");
        let cache = FolderCache::beside(&config);
        cache.enable().unwrap();
        let service = open(&config);
        let root = dir.path().join("docs");
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("file.txt"), "test").unwrap();
        service.handle_request(
            ClientIdentity::service(),
            IpcRequest::FolderRootAdd {
                id: "files".into(),
                path: root.to_string_lossy().to_string(),
            },
        );
        service.run_update("files", IndexAction::Rebuild);
        (dir, cache, service)
    }

    #[test]
    fn disk_full_keeps_new_rows_live_and_retries_durable_publication() {
        let (dir, cache, service) = setup();
        std::fs::write(dir.path().join("docs/new.txt"), "test").unwrap();
        let mut publication = service
            .prepare_update("files", IndexAction::Reconcile)
            .unwrap()
            .run(&FolderScanCancellation::new())
            .unwrap();
        publication.staged = Some(Err(io::ErrorKind::StorageFull.into()));
        let IpcResponse::FolderRootReconciled {
            root,
            indexed_entries,
            ..
        } = service.finish_update("files", Ok(publication))
        else {
            panic!("live result lost")
        };
        assert_eq!(indexed_entries, 2);
        assert!(root.detail.unwrap().contains("disk full"));
        assert_eq!(
            service
                .query_engine
                .borrow()
                .as_ref()
                .unwrap()
                .documents()
                .count(),
            2
        );
        assert!(cache.read("files", 1_000_000).is_err());
        let generation = *service.generation.borrow();
        service.run_update("files", IndexAction::Reconcile);
        assert_eq!(*service.generation.borrow(), generation);
        let reopened = open(&dir.path().join("settings"));
        assert!(matches!(
            reopened.run_update("files", IndexAction::Restore),
            IpcResponse::FolderRootReconciled {
                indexed_entries: 2,
                ..
            }
        ));
    }
    #[test]
    fn damaged_marker_never_silently_orphans_cached_paths_on_removal() {
        let (dir, cache, service) = setup();
        drop(service);
        std::fs::write(cache.policy_path(), "invalid").unwrap();
        let service = open(&dir.path().join("settings"));
        let response = service.run_update("files", IndexAction::Remove);
        assert_eq!(response.error_code(), Some(IpcErrorCode::PermissionDenied));
        assert!(service.folder_root_paths().contains_key("files"));
    }

    #[test]
    fn failed_stage_discards_obsolete_data_and_unchanged_scan_retries() {
        let (dir, cache, service) = setup();
        let marker = cache.policy_path();
        let content = std::fs::read(&marker).unwrap();
        std::fs::write(&marker, b"bad").unwrap();
        std::fs::write(dir.path().join("docs/added.txt"), "test").unwrap();
        let publication = service
            .prepare_update("files", IndexAction::Reconcile)
            .unwrap()
            .run(&FolderScanCancellation::new());
        std::fs::write(marker, content).unwrap();
        let response = service.finish_update("files", publication);
        let IpcResponse::FolderRootReconciled { root, .. } = response else {
            panic!("expected scan")
        };
        assert!(root.detail.unwrap().contains("snapshot unavailable"));
        assert!(cache.read("files", 1_000_000).is_err());
        service.run_update("files", IndexAction::Reconcile);
        let restarted = open(&dir.path().join("settings"));
        assert!(matches!(
            restarted.run_update("files", IndexAction::Restore),
            IpcResponse::FolderRootReconciled {
                indexed_entries: 2,
                ..
            }
        ));
    }

    #[test]
    fn startup_recovers_owned_staging_files_and_keeps_unrelated_files() {
        let (dir, cache, service) = setup();
        drop(service);
        let orphan = cache.directory().join(".ffinder-pending-test");
        let keep = cache.directory().join("personal.txt");
        std::fs::write(&orphan, b"interrupted").unwrap();
        std::fs::write(&keep, b"example").unwrap();
        let service = open(&dir.path().join("settings"));
        assert!(!orphan.exists());
        assert!(keep.exists());
        let job = service
            .prepare_update("files", IndexAction::Restore)
            .unwrap();
        service.finish_update("files", job.run(&FolderScanCancellation::new()));
        service.run_update("files", IndexAction::Reconcile);
        let verified = *service.generation.borrow();
        service.run_update("files", IndexAction::Reconcile);
        assert_eq!(*service.generation.borrow(), verified);
    }

    /// Reports every path as created, moved or removed.
    fn patch(service: &ServiceCore, paths: Vec<PathBuf>) -> IpcResponse {
        let mut job = service.prepare_update("files", IndexAction::Patch).unwrap();
        job.paths = paths.into_iter().map(|path| (path, true)).collect();
        service.finish_update("files", job.run(&FolderScanCancellation::new()))
    }

    #[test]
    fn patch_publishes_a_file_edit_without_scanning_or_rewriting_the_cache() {
        let (dir, cache, service) = setup();
        let docs = dir.path().join("docs");
        let status = service.folder_roots.borrow().clone();
        let cached = cache.read("files", 1_000_000).unwrap();
        let before = service.generation.borrow().unwrap();
        std::fs::rename(docs.join("file.txt"), docs.join("moved.txt")).unwrap();
        let response = patch(
            &service,
            vec![docs.join("file.txt"), docs.join("moved.txt")],
        );
        assert!(matches!(
            response,
            IpcResponse::FolderRootReconciled {
                indexed_entries: 1,
                ..
            }
        ));
        let published = service.generation.borrow().unwrap();
        assert!(published.get() > before.get());
        {
            let engine = service.query_engine.borrow();
            let mut rows = engine.as_ref().unwrap().documents();
            assert!(rows.next().unwrap().path().ends_with("/moved.txt"));
            assert!(rows.next().is_none());
        }
        assert!(service.pending_scans.borrow().is_empty());
        assert_eq!(*service.folder_roots.borrow(), status);
        assert_eq!(cache.read("files", 1_000_000).unwrap(), cached);

        patch(&service, vec![docs.join("moved.txt")]);
        assert_eq!(service.generation.borrow().unwrap(), published);
    }

    #[test]
    fn doubtful_or_outdated_patch_queues_a_full_scan() {
        let (dir, _cache, service) = setup();
        let docs = dir.path().join("docs");
        std::fs::create_dir(docs.join("new")).unwrap();
        patch(&service, vec![docs.join("new")]);
        assert!(service.pending_scans.borrow().is_empty());
        patch(&service, vec![docs.join("SHORT~1")]);
        assert_eq!(
            service.pending_scans.borrow_mut().pop_front().as_deref(),
            Some("files")
        );

        let mut job = service.prepare_update("files", IndexAction::Patch).unwrap();
        std::fs::write(docs.join("late.txt"), "x").unwrap();
        job.paths = ChangedPaths::from([(docs.join("late.txt"), true)]);
        let result = job.run(&FolderScanCancellation::new());
        service.run_update("files", IndexAction::Rebuild);
        service.finish_update("files", result);
        assert_eq!(service.pending_scans.borrow().front().unwrap(), "files");
    }

    #[test]
    fn path_queue_groups_many_changes_and_scans_only_for_the_whole_root() {
        let (dir, _cache, service) = setup();
        let docs = dir.path().join("docs");
        let file = |folder: &str, i: usize| (docs.join(folder).join(i.to_string()), false);
        let queued = || service.pending_paths.borrow()["files"].clone();
        let one = |moved| (docs.join("app/one"), moved);
        service.queue_folder_paths("files", [one(false), one(true), one(false)]);
        assert_eq!(queued(), ChangedPaths::from([one(true)]));

        let many = 0..=3 * MAX_PENDING_PATHS;
        service.queue_folder_paths("files", many.clone().map(|i| file("app/deep/er", i)));
        let expected = [one(true), (docs.join("app/deep/er"), true)];
        assert_eq!(queued(), ChangedPaths::from(expected));
        assert!(service.pending_scans.borrow().is_empty());

        service.queue_folder_paths("files", many.map(|i| file("", i)));
        assert!(service.pending_paths.borrow().is_empty());
        assert_eq!(service.pending_scans.borrow().len(), 1);
        service.queue_folder_paths("files", [one(true)]);
        assert!(service.pending_paths.borrow().is_empty());
    }
}
