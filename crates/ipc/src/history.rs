//! A bounded record of observed changes. Only the live watcher can append paths.
use super::*;
use FolderRootWatchEventKind as ChangeKind;

const HEADER: &[u8] = b"FFCHANGES1";
const WEEK: u64 = 7 * 86400;
const MAX_EVENTS: usize = 10_000;
const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_PATH: usize = 8192;
const PAGE_BYTES: usize = 48 * 1024;

pub(super) fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HistoryAction {
    /// Newest first. Zero starts at the most recent event.
    Before(u64),
    Enable,
    Disable,
    Clear,
}

impl HistoryAction {
    pub(super) fn encode(self, out: &mut Vec<u8>) {
        match self {
            Self::Before(id) => {
                out.push(0);
                write_u64(out, id);
            }
            Self::Enable => out.push(1),
            Self::Disable => out.push(2),
            Self::Clear => out.push(3),
        }
    }

    pub(super) fn decode(cursor: &mut ByteCursor<'_>) -> Result<Self, IpcError> {
        match cursor.read_u8()? {
            0 => Ok(Self::Before(cursor.read_u64()?)),
            1 => Ok(Self::Enable),
            2 => Ok(Self::Disable),
            3 => Ok(Self::Clear),
            _ => Err(malformed("invalid history operation")),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FileChange {
    pub id: u64,
    pub time: u64,
    pub kind: ChangeKind,
    pub path: String,
}

impl FileChange {
    fn size(&self) -> usize {
        self.path.len() + 25
    }
    fn encode(&self, out: &mut Vec<u8>) {
        write_u64(out, self.id);
        write_u64(out, self.time);
        out.push(encode_folder_root_watch_event_kind(self.kind));
        write_string(out, &self.path);
    }

    fn decode(cursor: &mut ByteCursor<'_>) -> Result<Self, IpcError> {
        let id = cursor.read_u64()?;
        let time = cursor.read_u64()?;
        let kind = decode_folder_root_watch_event_kind(cursor.read_u8()?)?;
        let path = cursor.read_string()?;
        if path.len() > MAX_PATH || id == 0 {
            return Err(malformed("invalid change record"));
        }
        Ok(Self {
            id,
            time,
            kind,
            path,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HistoryPage {
    pub enabled: bool,
    pub more: bool,
    pub truncated: bool,
    pub events: Vec<FileChange>,
}

impl HistoryPage {
    pub(super) fn encode(&self, out: &mut Vec<u8>) {
        out.extend([
            u8::from(self.enabled),
            u8::from(self.more),
            u8::from(self.truncated),
        ]);
        write_u64(out, self.events.len() as u64);
        for event in &self.events {
            event.encode(out);
        }
    }

    pub(super) fn decode(cursor: &mut ByteCursor<'_>) -> Result<Self, IpcError> {
        let enabled = decode_bool(cursor.read_u8()?)?;
        let more = decode_bool(cursor.read_u8()?)?;
        let truncated = decode_bool(cursor.read_u8()?)?;
        let count = cursor.read_count(25)?;
        let events = (0..count)
            .map(|_| FileChange::decode(cursor))
            .collect::<Result<_, _>>()?;
        Ok(Self {
            enabled,
            more,
            truncated,
            events,
        })
    }
}

pub(super) struct Activity {
    path: PathBuf,
    enabled: bool,
    damaged: bool,
    dirty: bool,
    last_save: u64,
    since: std::time::Instant,
    truncated: bool,
    size: usize,
    events: VecDeque<FileChange>,
}

impl Activity {
    pub(super) fn load(config: &Path, time: u64) -> Self {
        let mut path = config.as_os_str().to_owned();
        path.push(".changes");
        let path = PathBuf::from(path);
        let mut log = Self {
            path,
            enabled: false,
            damaged: false,
            dirty: false,
            last_save: time,
            since: std::time::Instant::now(),
            truncated: false,
            size: 0,
            events: VecDeque::new(),
        };
        match log.read() {
            Ok(()) => {
                log.enabled = true;
                log.expire(time);
                // Nothing is known about the time the service was stopped.
                log.add(time, ChangeKind::Online, String::new());
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(_) => {
                log.damaged = true;
                log.events.clear();
                log.size = 0;
            }
        }
        log
    }

    fn read(&mut self) -> io::Result<()> {
        use std::io::Read;
        let invalid = || io::Error::other("invalid activity file");
        let meta = fs::symlink_metadata(&self.path)?;
        if !meta.is_file() || meta.len() > MAX_BYTES as u64 + 32 {
            return Err(invalid());
        }
        let mut data = Vec::new();
        fs::File::open(&self.path)?
            .take(MAX_BYTES as u64 + 33)
            .read_to_end(&mut data)?;
        let mut cursor = ByteCursor::new(data.strip_prefix(HEADER).ok_or_else(invalid)?);
        self.truncated =
            decode_bool(cursor.read_u8().map_err(|_| invalid())?).map_err(|_| invalid())?;
        let count = cursor.read_count(25).map_err(|_| invalid())?;
        if count > MAX_EVENTS {
            return Err(invalid());
        }
        for _ in 0..count {
            let item = FileChange::decode(&mut cursor).map_err(|_| invalid())?;
            if self.events.back().is_some_and(|last| last.id >= item.id) {
                return Err(invalid());
            }
            self.size += item.size();
            self.events.push_back(item);
        }
        if !cursor.is_empty() || self.size > MAX_BYTES {
            return Err(invalid());
        }
        Ok(())
    }

    fn save(&mut self) -> io::Result<()> {
        let mut out = HEADER.to_vec();
        out.push(u8::from(self.truncated));
        write_u64(&mut out, self.events.len() as u64);
        for event in &self.events {
            event.encode(&mut out);
        }
        write_atomic(&self.path, &out, "ffinder-activity-")?;
        self.dirty = false;
        Ok(())
    }

    fn expire(&mut self, time: u64) {
        while self
            .events
            .front()
            .is_some_and(|e| time.saturating_sub(e.time) >= WEEK || e.time > time)
        {
            self.pop();
        }
    }

    fn pop(&mut self) {
        if let Some(item) = self.events.pop_front() {
            self.size -= item.size();
            self.dirty = true;
        }
    }

    fn add(&mut self, time: u64, kind: ChangeKind, path: String) {
        if !self.enabled {
            return;
        }
        if path.len() > MAX_PATH {
            self.truncated = true;
            self.dirty = true;
            return;
        }
        let id = self.events.back().map_or(1, |e| e.id.saturating_add(1));
        let item = FileChange {
            id,
            time,
            kind,
            path,
        };
        while self.events.len() >= MAX_EVENTS || self.size + item.size() > MAX_BYTES {
            self.pop();
            self.truncated = true;
        }
        self.size += item.size();
        self.events.push_back(item);
        self.dirty = true;
    }

    fn page(&self, before: u64) -> HistoryPage {
        let mut page = HistoryPage {
            enabled: self.enabled,
            more: false,
            truncated: self.truncated,
            events: vec![],
        };
        let mut bytes = 0;
        for item in self
            .events
            .iter()
            .rev()
            .filter(|e| before == 0 || e.id < before)
        {
            bytes += item.size();
            if bytes > PAGE_BYTES || page.events.len() >= 150 {
                page.more = true;
                break;
            }
            page.events.push(item.clone());
        }
        page
    }

    fn change(&mut self, action: HistoryAction, time: u64) -> io::Result<HistoryPage> {
        self.expire(time);
        if action == HistoryAction::Disable {
            match fs::remove_file(&self.path) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
            self.enabled = false;
            self.damaged = false;
            self.dirty = false;
        }
        if self.damaged {
            return Err(io::Error::other("unreadable history"));
        }
        if matches!(action, HistoryAction::Clear | HistoryAction::Disable) {
            self.events.clear();
            self.size = 0;
            self.truncated = false;
            self.dirty = self.enabled;
        }
        if action == HistoryAction::Enable && !self.enabled {
            self.save()?;
            self.enabled = true;
            self.since = std::time::Instant::now();
        }
        if action == HistoryAction::Clear {
            self.since = std::time::Instant::now();
        }
        if self.dirty {
            self.save()?;
        }
        let before = match action {
            HistoryAction::Before(id) => id,
            _ => 0,
        };
        Ok(self.page(before))
    }
}

impl ServiceCore {
    pub(super) fn handle_history(&self, sid: &str, action: HistoryAction) -> IpcResponse {
        let denied = |message: &str| IpcResponse::Error {
            code: IpcErrorCode::PermissionDenied,
            message: message.into(),
        };
        if !matches!(&*self.shutdown_policy.borrow(), ShutdownPolicy::RequireOwnerSid(owner) if owner == sid)
        {
            return denied("Only the owner of the index can use change history.");
        }
        let mut log = self.history.borrow_mut();
        let Some(log) = log.as_mut() else {
            return denied("History needs an unredirected local profile.");
        };
        match log.change(action, now()) {
            Ok(page) => IpcResponse::ChangeHistory(page),
            Err(_) => {
                denied("Could not read or save history. Check permissions or disable and clear it.")
            }
        }
    }

    #[must_use]
    pub fn recording_changes(&self) -> bool {
        self.history
            .borrow()
            .as_ref()
            .is_some_and(|log| log.enabled)
    }

    pub fn prune_history(&self) {
        let mut history = self.history.borrow_mut();
        let Some(log) = history.as_mut().filter(|log| log.enabled) else {
            return;
        };
        let roots = self.folder_root_paths();
        let before = log.events.len();
        log.events.retain(|event| {
            event.path.is_empty()
                || roots.iter().any(|(id, root)| {
                    let path = Path::new(&event.path);
                    path.starts_with(root) && self.allows_history_path(id, path)
                })
        });
        if log.events.len() != before {
            log.size = log.events.iter().map(FileChange::size).sum();
            log.dirty = true;
            if log.save().is_err() {
                log.truncated = true;
            }
        }
    }

    #[must_use]
    pub fn is_history_file(&self, path: &Path) -> bool {
        self.history.borrow().as_ref().is_some_and(|log| {
            path.as_os_str().eq_ignore_ascii_case(log.path.as_os_str())
                || (path.parent() == log.path.parent()
                    && path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .is_some_and(|n| n.starts_with("ffinder-activity-")))
        })
    }

    pub fn observe_change(
        &self,
        root: &str,
        kind: ChangeKind,
        path: &Path,
        observed: std::time::Instant,
    ) {
        if !self.recording_changes() || !self.allows_history_path(root, path) {
            return;
        }
        let mut history = self.history.borrow_mut();
        let Some(log) = history.as_mut() else {
            return;
        };
        if observed <= log.since {
            return;
        }
        if let Some(path) = path.to_str() {
            log.add(now(), kind, path.into());
        }
    }

    pub fn observe_change_gap(&self) {
        if let Some(log) = self.history.borrow_mut().as_mut() {
            log.add(now(), ChangeKind::Overflow, String::new());
        }
    }

    pub fn flush_changes(&self, force: bool) {
        if let Some(log) = self.history.borrow_mut().as_mut()
            && log.enabled
        {
            let time = now();
            log.expire(time);
            if log.dirty && (force || time.abs_diff(log.last_save) >= 30) {
                log.last_save = time;
                if log.save().is_err() {
                    log.truncated = true;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn new_exclusions_and_removed_locations_also_prune_file_history() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("files");
        fs::create_dir(&root).unwrap();
        let service = ServiceCore::with_profile_cache(
            ServiceState::ready(SnapshotGeneration::new(1), vec![], vec![]),
            ServiceLimits::default(),
            dir.path().join("folders"),
            true,
        )
        .unwrap();
        service.set_shutdown_policy(ShutdownPolicy::RequireOwnerSid("owner".into()));
        let send = |request| service.handle_request(ClientIdentity::local_user("owner"), request);
        send(IpcRequest::FolderRootAdd {
            id: "files".into(),
            path: root.to_string_lossy().into_owned(),
        });
        send(IpcRequest::ChangeHistory(HistoryAction::Enable));
        let count = || match send(IpcRequest::ChangeHistory(HistoryAction::Before(0))) {
            IpcResponse::ChangeHistory(page) => page.events.len(),
            _ => panic!("missing history"),
        };
        let before = std::time::Instant::now();
        std::thread::sleep(std::time::Duration::from_millis(1));
        send(IpcRequest::ChangeHistory(HistoryAction::Clear));
        service.observe_change("files", ChangeKind::Created, &root.join("old.txt"), before);
        assert_eq!(count(), 0);
        let observed = std::time::Instant::now() + std::time::Duration::from_millis(1);
        service.observe_change(
            "files",
            ChangeKind::Created,
            &root.join("test.tmp"),
            observed,
        );
        service.observe_change(
            "files",
            ChangeKind::Modified,
            &root.join("keep.txt"),
            observed,
        );
        assert_eq!(count(), 2);
        send(IpcRequest::FolderExclusions {
            id: "files".into(),
            exclusions: Some(vec!["*.tmp".into()]),
        });
        assert_eq!(count(), 1);
        send(IpcRequest::FolderRootRemove { id: "files".into() });
        assert_eq!(count(), 0);
    }
    #[test]
    fn only_the_owner_can_view_or_enable_and_protocol_roundtrips() {
        let dir = tempfile::tempdir().unwrap();
        let service = ServiceCore::with_profile_cache(
            ServiceState::ready(SnapshotGeneration::new(1), vec![], vec![]),
            ServiceLimits::default(),
            dir.path().join("folders"),
            true,
        )
        .unwrap();
        service.set_shutdown_policy(ShutdownPolicy::RequireOwnerSid("owner".into()));
        for action in [
            HistoryAction::Enable,
            HistoryAction::Before(17),
            HistoryAction::Clear,
            HistoryAction::Disable,
        ] {
            let request = IpcRequest::ChangeHistory(action);
            let envelope = IpcEnvelope::request(
                RequestId::new(2),
                ClientIdentity::local_user("owner"),
                request.clone(),
            );
            assert_eq!(IpcEnvelope::decode(&envelope.encode()).unwrap(), envelope);
            let denied = service.handle_request_for_client("someone", true, request.clone());
            assert_eq!(denied.error_code(), Some(IpcErrorCode::PermissionDenied));
            let response = service.handle_request_for_client("owner", false, request);
            assert!(matches!(response, IpcResponse::ChangeHistory(_)));
            let reply = IpcEnvelope::response(RequestId::new(2), response);
            assert_eq!(IpcEnvelope::decode(&reply.encode()).unwrap(), reply);
        }
    }
    #[test]
    fn history_needs_consent_and_expires_and_clears_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("folders");
        let mut log = Activity::load(&config, 10);
        let path = log.path.clone();
        let add = |log: &mut Activity, at| log.add(at, ChangeKind::Created, "private.txt".into());
        add(&mut log, 10);
        assert!(log.events.is_empty());
        assert!(!path.exists());
        log.change(HistoryAction::Enable, 10).unwrap();
        add(&mut log, 11);
        log.save().unwrap();
        let mut log = Activity::load(&config, 15);
        assert!(log.events.iter().any(|e| e.path == "private.txt"));
        log.expire(WEEK + 11);
        assert!(!log.events.iter().any(|e| e.path == "private.txt"));
        add(&mut log, WEEK + 13);
        log.change(HistoryAction::Clear, WEEK + 14).unwrap();
        assert!(log.enabled && log.events.is_empty());
        assert!(
            !fs::read(&path)
                .unwrap()
                .windows(11)
                .any(|s| s == b"private.txt")
        );
        log.change(HistoryAction::Disable, WEEK + 15).unwrap();
        assert!(!path.exists());
        add(&mut log, WEEK + 16);
        assert!(log.events.is_empty());
    }

    #[test]
    fn pages_fit_the_pipe_without_skipping_rows() {
        let dir = tempfile::tempdir().unwrap();
        let mut log = Activity::load(&dir.path().join("folders"), 100);
        log.change(HistoryAction::Enable, 100).unwrap();
        for n in 0..800 {
            log.add(101, ChangeKind::Modified, format!("{}{n}", "a".repeat(220)));
        }
        let mut before = 0;
        let mut ids = Vec::new();
        loop {
            let page = log.page(before);
            let mut bytes = vec![];
            page.encode(&mut bytes);
            assert!(bytes.len() < MAX_REQUEST_BYTES - 1024);
            assert_eq!(
                HistoryPage::decode(&mut ByteCursor::new(&bytes)).unwrap(),
                page
            );
            ids.extend(page.events.iter().map(|event| event.id));
            if !page.more {
                break;
            }
            before = *ids.last().unwrap();
        }
        assert_eq!(ids, (1..=800).rev().collect::<Vec<_>>());
    }
}
