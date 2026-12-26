//! Owner-only controls. Only complete configuration writes become visible.
use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum IndexingAction {
    Status = 0,
    Pause15 = 1,
    Pause60 = 2,
    PauseUntilResumed = 3,
    Resume = 4,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum IndexingStatus {
    #[default]
    Running,
    /// Unix seconds at which indexing resumes.
    Until(u64),
    Manual,
}

fn pause_path(config: &Path) -> PathBuf {
    let mut name = config.as_os_str().to_os_string();
    name.push(".pause");
    name.into()
}

pub(super) fn load_pause(config: &Path) -> IndexingStatus {
    let path = pause_path(config);
    if !fs::metadata(&path).is_ok_and(|info| info.len() <= 20) {
        return IndexingStatus::Running;
    }
    match fs::read_to_string(path).as_deref() {
        Ok("manual") => IndexingStatus::Manual,
        Ok(value) => value
            .parse()
            .ok()
            .map_or(IndexingStatus::Running, IndexingStatus::Until),
        Err(_) => IndexingStatus::Running,
    }
}

pub(super) fn parse_exclusions(entries: &[String]) -> Result<Vec<FolderRule>, &'static str> {
    if entries.len() > 128 {
        return Err("Use up to 128 exclusions.");
    }
    let mut rules = Vec::new();
    for entry in entries {
        let value = entry.trim();
        let pattern = value.strip_prefix("*.");
        if value.len() > 512
            || entry.chars().any(char::is_control)
            || value.contains([':', '?', '<', '>', '|', '"'])
            || pattern.unwrap_or(value).contains('*')
            || matches!(value, "." | "..")
        {
            return Err("Use a name, relative path prefix or *.extension.");
        }
        let rule = if let Some(ext) = pattern {
            if ext.is_empty() || ext.contains(['/', '\\']) {
                return Err("Enter an extension such as *.tmp.");
            }
            FolderRule::suffix(format!(".{ext}"))
        } else if value.contains(['/', '\\']) {
            FolderRule::prefix(value)
        } else {
            FolderRule::name(value)
        };
        rules.push(
            rule.map_err(|_| "Invalid exclusion. Use a relative path without .. components.")?,
        );
    }
    Ok(rules)
}

fn error(code: IpcErrorCode, message: &str) -> IpcResponse {
    IpcResponse::Error {
        code,
        message: message.into(),
    }
}

pub(super) fn paused_error() -> IpcResponse {
    error(
        IpcErrorCode::AlreadyExists,
        "Indexing is paused. Resume it in Settings before scanning.",
    )
}

impl ServiceCore {
    pub(super) fn owns_index(&self, sid: &str) -> bool {
        matches!(&*self.shutdown_policy.borrow(), ShutdownPolicy::RequireOwnerSid(owner) if owner == sid)
    }

    /// Resolve exclusions even for a deleted or renamed path.
    #[must_use]
    pub fn allows_history_path(&self, id: &str, path: &Path) -> bool {
        let Some(config) = &self.folder_root_config else {
            return false;
        };
        let config = config.borrow();
        let cache = config.cache.as_ref().map(|cache| cache.directory());
        config
            .store
            .roots()
            .iter()
            .find(|root| root.id().as_str() == id)
            .is_some_and(|root| root.allows_history_path(path, cache))
    }

    pub(super) fn reported_roots(&self) -> Vec<FolderRootStatus> {
        let mut roots = self.folder_roots.borrow().clone();
        if self.paused_at(indexing::unix_seconds()) {
            for root in &mut roots {
                if root.freshness != FolderRootFreshness::Offline {
                    root.freshness = FolderRootFreshness::Stale;
                }
                root.detail
                    .get_or_insert_default()
                    .push_str(" | Indexing paused. Results may be out of date.");
            }
        }
        roots
    }

    fn resume_indexing(&self) {
        if self.indexing.replace(IndexingStatus::Running) != IndexingStatus::Running {
            for id in self.folder_root_paths().into_keys() {
                self.queue_folder_check(id, None);
            }
        }
    }

    pub(super) fn paused_at(&self, now: u64) -> bool {
        if matches!(self.indexing.get(), IndexingStatus::Until(end) if now >= end) {
            self.resume_indexing();
        }
        self.indexing.get() != IndexingStatus::Running
    }

    pub(super) fn handle_indexing(&self, action: IndexingAction, now: u64) -> IpcResponse {
        self.paused_at(now);
        let status = match action {
            IndexingAction::Status => return IpcResponse::Indexing(self.indexing.get()),
            IndexingAction::Pause15 => IndexingStatus::Until(now.saturating_add(900)),
            IndexingAction::Pause60 => IndexingStatus::Until(now.saturating_add(3600)),
            IndexingAction::PauseUntilResumed => IndexingStatus::Manual,
            IndexingAction::Resume => IndexingStatus::Running,
        };
        if let Some(config) = &self.folder_root_config {
            let path = pause_path(&config.borrow().path);
            let value = match status {
                IndexingStatus::Until(end) => end.to_string(),
                IndexingStatus::Manual => "manual".into(),
                IndexingStatus::Running => "0".into(),
            };
            if write_atomic(&path, value.as_bytes(), ".ffinder-pause-").is_err() {
                return error(
                    IpcErrorCode::PermissionDenied,
                    "Cannot save the indexing setting. Check profile permissions.",
                );
            }
        }
        if status == IndexingStatus::Running {
            self.resume_indexing();
        } else {
            self.indexing.set(status);
        }
        IpcResponse::Indexing(status)
    }

    pub(super) fn handle_exclusions(
        &self,
        id: String,
        exclusions: Option<Vec<String>>,
    ) -> IpcResponse {
        let Some(config) = &self.folder_root_config else {
            return error(
                IpcErrorCode::InvalidQuery,
                "Exclusions require saved folder settings.",
            );
        };
        let mut config = config.borrow_mut();
        let Some(root) = config
            .store
            .roots()
            .iter()
            .find(|root| root.id().as_str() == id)
            .cloned()
        else {
            return error(IpcErrorCode::NotFound, "This location no longer exists.");
        };
        let Some(entries) = exclusions else {
            let entries: Vec<_> = root
                .exclude_rules()
                .iter()
                .map(|rule| match rule {
                    FolderRule::Name(value) | FolderRule::Prefix(value) => value.clone(),
                    FolderRule::Suffix(value) => format!("*{value}"),
                    FolderRule::Contains(_) => String::new(),
                })
                .collect();
            // The original file format has additional rule types. Never
            // silently convert or drop a rule the editor cannot represent.
            if parse_exclusions(&entries).as_deref() != Ok(root.exclude_rules()) {
                return error(
                    IpcErrorCode::InvalidQuery,
                    "This location has custom rules. Edit them in the folder configuration file.",
                );
            }
            return IpcResponse::FolderExclusions {
                id,
                exclusions: entries,
            };
        };
        let rules = match parse_exclusions(&entries) {
            Ok(rules) => rules,
            Err(message) => return error(IpcErrorCode::InvalidQuery, message),
        };
        if rules != root.exclude_rules() {
            let mut candidate = config.store.clone();
            candidate.replace_exclusions(root.id(), rules);
            if config.cache_error
                || config
                    .cache
                    .as_ref()
                    .is_some_and(|cache| cache.discard(&id).is_err())
            {
                return error(
                    IpcErrorCode::PermissionDenied,
                    "Cannot clear the old index. Check cache permissions and retry.",
                );
            }
            config.persisted.remove(&id);
            // The path is identical. Restarting its watcher would create a gap.
            if let Err(failure) = config.commit(candidate, []) {
                return failure;
            }
            // Drop old rows immediately, before replying. An outstanding scan
            // has an older generation and cannot republish the old rules.
            let generation = self.following_generation();
            let next = self.query_engine.borrow().as_ref().map(|engine| {
                Arc::new(engine.rebuild_folder(generation, &id, FolderRows::default()))
            });
            self.generation.replace(Some(generation));
            self.query_engine.replace(next);
            self.pending_checks.borrow_mut().remove(&id);
            self.pending_paths.borrow_mut().remove(&id);
            self.queue_folder_scan(id.clone());
            self.replace_folder_root_status(FolderRootStatus::stale(
                &id,
                root.root_path().to_string_lossy(),
                "Exclusions changed. Waiting to scan.",
            ));
        }
        IpcResponse::FolderExclusions {
            id,
            exclusions: entries,
        }
    }
}
