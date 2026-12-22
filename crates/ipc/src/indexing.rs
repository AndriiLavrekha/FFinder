//! Only the service thread publishes a generation. Workers own the scan and
//! build a complete replacement from an immutable snapshot.
use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum IndexAction {
    Reconcile,
    Rebuild,
    Remove,
}

pub(super) struct IndexJob {
    config: FolderRootConfig,
    previous: Option<Arc<QueryEngine>>,
    generation: SnapshotGeneration,
    action: IndexAction,
}

pub(super) struct Publication {
    #[cfg(windows)]
    pub(super) complete: bool,
    root: Option<FolderRootStatus>,
    generation: SnapshotGeneration,
    engine: QueryEngine,
    indexed_entries: usize,
    action: IndexAction,
}

impl IndexJob {
    pub(super) fn run(self, stop: &FolderScanCancellation) -> Result<Publication, IpcResponse> {
        let mut documents = Vec::new();
        if let Some(engine) = self.previous {
            documents.extend(
                engine
                    .documents()
                    .iter()
                    .filter(|doc| !document_is_from_folder_root(doc, self.config.id().as_str()))
                    .cloned(),
            );
        }
        let mut publication_root = None;
        let mut indexed_entries = 0;
        #[cfg(windows)]
        let mut complete = false;
        if self.action != IndexAction::Remove {
            let report = scan_folder_root(&self.config, &FolderScanOptions::default(), stop)
                .map_err(|_| IpcResponse::Error {
                    code: IpcErrorCode::PermissionDenied,
                    message: "folder scan failed; previous results retained".into(),
                })?;
            let detail = if self.action == IndexAction::Rebuild {
                "recursive scan completed; stale until reconciliation"
            } else {
                "reconciliation completed; stale until watcher baseline is active"
            };
            publication_root = Some(folder_root_status_from_scan_report(
                &report,
                detail,
                "partial coverage: entry or depth limit reached; choose a smaller root",
            ));
            indexed_entries = report.documents.len();
            #[cfg(windows)]
            {
                complete = !report.limit_reached && report.state != ScannedFolderRootState::Offline;
            }
            documents.extend(report.documents);
        }
        Ok(Publication {
            #[cfg(windows)]
            complete,
            root: publication_root,
            generation: self.generation,
            indexed_entries,
            action: self.action,
            engine: QueryEngine::build(self.generation, documents),
        })
    }
}

impl ServiceCore {
    /// Coalesce duplicate notifications without losing a follow-up scan for
    /// edits observed during a running scan.
    pub fn queue_folder_scan(&self, id: String) {
        let mut queue = self.pending_scans.borrow_mut();
        if !queue.contains(&id) {
            queue.push_back(id);
        }
    }

    fn following_generation(&self) -> SnapshotGeneration {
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
            config,
            previous: self.query_engine.borrow().clone(),
            generation: self.following_generation(),
            action,
        })
    }

    pub(super) fn run_update(&self, id: &str, action: IndexAction) -> IpcResponse {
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
            root,
            generation,
            engine,
            indexed_entries,
            action,
            ..
        } = match result {
            Ok(p) => p,
            Err(response) => {
                if let Some(config) = self.folder_root_config_for_id(id) {
                    self.replace_folder_root_status(FolderRootStatus::stale(
                        id,
                        config.root_path().to_string_lossy(),
                        "scan failed; previous results retained. Check permissions and retry.",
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
        let response = if let Some(root) = root {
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
                .is_empty()
        );
        assert_eq!(service.folder_root_paths()["files"], replacement.path());
    }
}
