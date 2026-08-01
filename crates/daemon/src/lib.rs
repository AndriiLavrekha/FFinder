//! Service-hosted live replay orchestration for FFinder.

use std::collections::{BTreeMap, VecDeque};
#[cfg(windows)]
use std::ffi::c_void;
use std::fmt;
#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
#[cfg(windows)]
use std::ptr::null_mut;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ffinder_core_model::{
    CurrentJournalState, DirtyVolumeReason, DirtyVolumeState, JournalCheckpoint,
    JournalReplayBatch, JournalReplayCycleOutcome, JournalReplayRequest,
    JournalReplayStartDecision, SnapshotGeneration, SnapshotManifest, SnapshotManifestSegment,
    SnapshotSchemaVersion, SnapshotSegmentDescriptor, plan_journal_replay_from_checkpoint,
};
use ffinder_diagnostics::DiagnosticReason;
use ffinder_index_store::{SnapshotStore, SnapshotStoreError};
use ffinder_ipc::{
    ClientIdentity, FolderRootWatchEventKind, IpcRequest, IpcResponse, ServiceCore, ServiceHealth,
    ServiceState, VolumeFreshness, VolumeStatus,
};
use ffinder_query_engine::SearchDocument;
use ffinder_winfs_usn::{
    UsnJournalChangeKind, UsnJournalMetadata, UsnJournalReadBatch, UsnJournalReadError,
    UsnJournalReadLimits, UsnJournalReadOptions, UsnRecord, classify_usn_journal_change,
    collect_usn_journal_read_batches,
};

const FILE_NOTIFY_INFORMATION_HEADER_BYTES: usize = 12;
const FILE_ACTION_ADDED: u32 = 0x0000_0001;
const FILE_ACTION_REMOVED: u32 = 0x0000_0002;
const FILE_ACTION_MODIFIED: u32 = 0x0000_0003;
const FILE_ACTION_RENAMED_OLD_NAME: u32 = 0x0000_0004;
const FILE_ACTION_RENAMED_NEW_NAME: u32 = 0x0000_0005;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FolderWatcherEvent {
    root_id: String,
    kind: FolderRootWatchEventKind,
    path: PathBuf,
}

impl FolderWatcherEvent {
    #[must_use]
    pub fn new(root_id: impl Into<String>, kind: FolderRootWatchEventKind, path: PathBuf) -> Self {
        Self {
            root_id: root_id.into(),
            kind,
            path,
        }
    }

    #[must_use]
    pub fn root_id(&self) -> &str {
        &self.root_id
    }

    #[must_use]
    pub const fn kind(&self) -> FolderRootWatchEventKind {
        self.kind
    }

    #[must_use]
    pub fn path(&self) -> &PathBuf {
        &self.path
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FileNotifyParseError {
    TruncatedHeader {
        offset: usize,
    },
    TruncatedName {
        offset: usize,
        file_name_length: usize,
    },
    OddFileNameLength {
        offset: usize,
        file_name_length: usize,
    },
    InvalidNextEntryOffset {
        offset: usize,
        next_entry_offset: u32,
    },
    InvalidUtf16Name {
        offset: usize,
    },
    UnknownAction {
        offset: usize,
        action: u32,
    },
}

impl fmt::Display for FileNotifyParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TruncatedHeader { offset } => {
                write!(
                    formatter,
                    "FILE_NOTIFY_INFORMATION header at {offset} is truncated"
                )
            }
            Self::TruncatedName {
                offset,
                file_name_length,
            } => write!(
                formatter,
                "FILE_NOTIFY_INFORMATION name at {offset} is truncated; length {file_name_length}"
            ),
            Self::OddFileNameLength {
                offset,
                file_name_length,
            } => write!(
                formatter,
                "FILE_NOTIFY_INFORMATION name at {offset} has odd byte length {file_name_length}"
            ),
            Self::InvalidNextEntryOffset {
                offset,
                next_entry_offset,
            } => write!(
                formatter,
                "FILE_NOTIFY_INFORMATION at {offset} has invalid NextEntryOffset {next_entry_offset}"
            ),
            Self::InvalidUtf16Name { offset } => {
                write!(
                    formatter,
                    "FILE_NOTIFY_INFORMATION name at {offset} is not valid UTF-16"
                )
            }
            Self::UnknownAction { offset, action } => {
                write!(
                    formatter,
                    "FILE_NOTIFY_INFORMATION at {offset} has unknown action {action}"
                )
            }
        }
    }
}

pub fn parse_file_notify_information(
    root_id: impl Into<String>,
    root_path: PathBuf,
    buffer: &[u8],
) -> Result<Vec<FolderWatcherEvent>, FileNotifyParseError> {
    let root_id = root_id.into();
    let mut events = Vec::new();
    let mut offset = 0;

    loop {
        if buffer.len().saturating_sub(offset) < FILE_NOTIFY_INFORMATION_HEADER_BYTES {
            return Err(FileNotifyParseError::TruncatedHeader { offset });
        }

        let next_entry_offset = read_u32_le(buffer, offset);
        let action = read_u32_le(buffer, offset + 4);
        let file_name_length = read_u32_le(buffer, offset + 8) as usize;
        let name_start = offset + FILE_NOTIFY_INFORMATION_HEADER_BYTES;
        let name_end = name_start.saturating_add(file_name_length);
        if file_name_length % 2 != 0 {
            return Err(FileNotifyParseError::OddFileNameLength {
                offset,
                file_name_length,
            });
        }
        if name_end > buffer.len() {
            return Err(FileNotifyParseError::TruncatedName {
                offset,
                file_name_length,
            });
        }

        let units = buffer[name_start..name_end]
            .chunks_exact(2)
            .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
            .collect::<Vec<_>>();
        let relative_name = String::from_utf16(&units)
            .map_err(|_| FileNotifyParseError::InvalidUtf16Name { offset })?;
        let kind = file_notify_action_to_kind(action)
            .ok_or(FileNotifyParseError::UnknownAction { offset, action })?;
        events.push(FolderWatcherEvent::new(
            root_id.clone(),
            kind,
            root_path.join(relative_name),
        ));

        if next_entry_offset == 0 {
            break;
        }
        let next_entry_offset_usize = next_entry_offset as usize;
        if next_entry_offset_usize % 4 != 0
            || next_entry_offset_usize < FILE_NOTIFY_INFORMATION_HEADER_BYTES
            || offset.saturating_add(next_entry_offset_usize) >= buffer.len()
        {
            return Err(FileNotifyParseError::InvalidNextEntryOffset {
                offset,
                next_entry_offset,
            });
        }
        offset += next_entry_offset_usize;
    }

    Ok(events)
}

fn read_u32_le(buffer: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        buffer[offset],
        buffer[offset + 1],
        buffer[offset + 2],
        buffer[offset + 3],
    ])
}

fn file_notify_action_to_kind(action: u32) -> Option<FolderRootWatchEventKind> {
    match action {
        FILE_ACTION_ADDED => Some(FolderRootWatchEventKind::Created),
        FILE_ACTION_REMOVED => Some(FolderRootWatchEventKind::Removed),
        FILE_ACTION_MODIFIED => Some(FolderRootWatchEventKind::Modified),
        FILE_ACTION_RENAMED_OLD_NAME | FILE_ACTION_RENAMED_NEW_NAME => {
            Some(FolderRootWatchEventKind::Renamed)
        }
        _ => None,
    }
}

pub trait FolderWatcherRuntime {
    fn poll_once(&mut self) -> Vec<FolderWatcherEvent>;
}

#[derive(Clone, Debug, Default)]
pub struct ScriptedFolderWatcherRuntime {
    batches: VecDeque<Vec<FolderWatcherEvent>>,
}

impl ScriptedFolderWatcherRuntime {
    #[must_use]
    pub fn new(batches: Vec<Vec<FolderWatcherEvent>>) -> Self {
        Self {
            batches: batches.into(),
        }
    }
}

impl FolderWatcherRuntime for ScriptedFolderWatcherRuntime {
    fn poll_once(&mut self) -> Vec<FolderWatcherEvent> {
        self.batches.pop_front().unwrap_or_default()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WindowsFolderWatcherConfig {
    root_id: String,
    root_path: PathBuf,
    watch_subtree: bool,
    buffer_size_bytes: usize,
}

impl WindowsFolderWatcherConfig {
    pub fn new(
        root_id: impl Into<String>,
        root_path: PathBuf,
        watch_subtree: bool,
        buffer_size_bytes: usize,
    ) -> Result<Self, WindowsFolderWatcherError> {
        if buffer_size_bytes == 0 {
            return Err(WindowsFolderWatcherError::InvalidBufferSize { buffer_size_bytes });
        }
        Ok(Self {
            root_id: root_id.into(),
            root_path,
            watch_subtree,
            buffer_size_bytes,
        })
    }

    #[must_use]
    pub fn root_id(&self) -> &str {
        &self.root_id
    }

    #[must_use]
    pub fn root_path(&self) -> &PathBuf {
        &self.root_path
    }

    #[must_use]
    pub const fn watch_subtree(&self) -> bool {
        self.watch_subtree
    }

    #[must_use]
    pub const fn buffer_size_bytes(&self) -> usize {
        self.buffer_size_bytes
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WindowsFolderWatcherError {
    InvalidBufferSize { buffer_size_bytes: usize },
    InvalidWindowsString { field: &'static str },
    UnsupportedPlatform,
    Win32 { operation: &'static str, code: u32 },
    Parse(FileNotifyParseError),
}

impl fmt::Display for WindowsFolderWatcherError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidBufferSize { .. } => {
                write!(
                    formatter,
                    "folder watcher buffer size must be greater than zero"
                )
            }
            Self::InvalidWindowsString { field } => {
                write!(formatter, "{field} contains an embedded NUL")
            }
            Self::UnsupportedPlatform => {
                write!(formatter, "Windows folder watcher runtime is Windows-only")
            }
            Self::Win32 { operation, code } => {
                write!(formatter, "{operation} failed with Win32 error {code}")
            }
            Self::Parse(error) => write!(formatter, "file notification parse error: {error}"),
        }
    }
}

#[cfg(windows)]
pub struct WindowsFolderWatcherRuntime {
    config: WindowsFolderWatcherConfig,
    handle: DirectoryHandle,
}

#[cfg(not(windows))]
pub struct WindowsFolderWatcherRuntime {
    config: WindowsFolderWatcherConfig,
}

impl WindowsFolderWatcherRuntime {
    #[cfg(windows)]
    pub fn open(config: WindowsFolderWatcherConfig) -> Result<Self, WindowsFolderWatcherError> {
        Ok(Self {
            handle: DirectoryHandle::open(config.root_path())?,
            config,
        })
    }

    #[cfg(not(windows))]
    pub fn open(config: WindowsFolderWatcherConfig) -> Result<Self, WindowsFolderWatcherError> {
        let _ = config;
        Err(WindowsFolderWatcherError::UnsupportedPlatform)
    }

    #[cfg(windows)]
    pub fn poll_once_result(
        &mut self,
    ) -> Result<Vec<FolderWatcherEvent>, WindowsFolderWatcherError> {
        let mut buffer = vec![0_u8; self.config.buffer_size_bytes()];
        let mut bytes_returned = 0_u32;
        // SAFETY: `self.handle.raw` is an open directory handle; `buffer` is
        // valid writable storage for `buffer.len()` bytes; `bytes_returned`
        // points to initialized writable storage; no OVERLAPPED pointer is
        // supplied, so this is a synchronous call.
        let ok = unsafe {
            watcher_sys::ReadDirectoryChangesW(
                self.handle.raw,
                buffer.as_mut_ptr().cast::<c_void>(),
                buffer.len() as u32,
                if self.config.watch_subtree() { 1 } else { 0 },
                watcher_sys::FILE_NOTIFY_CHANGE_FILE_NAME
                    | watcher_sys::FILE_NOTIFY_CHANGE_DIR_NAME
                    | watcher_sys::FILE_NOTIFY_CHANGE_SIZE
                    | watcher_sys::FILE_NOTIFY_CHANGE_LAST_WRITE,
                &mut bytes_returned,
                null_mut(),
                None,
            )
        } != 0;
        if !ok {
            return Err(last_watcher_win32_error("ReadDirectoryChangesW"));
        }
        if bytes_returned == 0 {
            return Ok(vec![FolderWatcherEvent::new(
                self.config.root_id().to_owned(),
                FolderRootWatchEventKind::Overflow,
                self.config.root_path().clone(),
            )]);
        }
        parse_file_notify_information(
            self.config.root_id().to_owned(),
            self.config.root_path().clone(),
            &buffer[..bytes_returned as usize],
        )
        .map_err(WindowsFolderWatcherError::Parse)
    }

    #[cfg(not(windows))]
    pub fn poll_once_result(
        &mut self,
    ) -> Result<Vec<FolderWatcherEvent>, WindowsFolderWatcherError> {
        Err(WindowsFolderWatcherError::UnsupportedPlatform)
    }
}

impl FolderWatcherRuntime for WindowsFolderWatcherRuntime {
    fn poll_once(&mut self) -> Vec<FolderWatcherEvent> {
        self.poll_once_result().unwrap_or_else(|_| {
            vec![FolderWatcherEvent::new(
                self.config.root_id().to_owned(),
                FolderRootWatchEventKind::Offline,
                self.config.root_path().clone(),
            )]
        })
    }
}

/// Default per-poll notification buffer for thread-hosted watchers.
pub const THREADED_WATCHER_BUFFER_BYTES: usize = 64 * 1024;
const THREADED_WATCHER_OFFLINE_RETRY: Duration = Duration::from_millis(500);
const THREADED_WATCHER_DEFAULT_DRAIN: usize = 64;

/// Thread-hosted nonblocking watcher runtime.
///
/// One dedicated thread per configured root runs the blocking synchronous
/// `ReadDirectoryChangesW` adapter and forwards parsed events through a
/// channel, so `poll_once`/`poll_available_events` drain without blocking.
/// This satisfies the autonomous startup gate's nonblocking-watcher
/// requirement. An offline root keeps its thread alive: the offline event is
/// forwarded, then the thread retries reopening the root with a fixed
/// backoff until it recovers or the runtime stops.
pub struct ThreadedFolderWatcherRuntime {
    receiver: mpsc::Receiver<FolderWatcherEvent>,
    stop: Arc<AtomicBool>,
    workers: Vec<thread::JoinHandle<()>>,
    exited: mpsc::Receiver<()>,
}

impl ThreadedFolderWatcherRuntime {
    /// Opens every root eagerly (failing fast on invalid roots) and starts
    /// one watcher thread per root.
    pub fn start_for_roots(
        roots: Vec<(String, PathBuf)>,
    ) -> Result<Self, WindowsFolderWatcherError> {
        let (sender, receiver) = mpsc::channel();
        let (exit_sender, exited) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let mut workers = Vec::new();
        for (root_id, root_path) in roots {
            let config = WindowsFolderWatcherConfig::new(
                root_id,
                root_path,
                true,
                THREADED_WATCHER_BUFFER_BYTES,
            )?;
            let watcher = WindowsFolderWatcherRuntime::open(config.clone())?;
            let sender = sender.clone();
            let exit_sender = exit_sender.clone();
            let stop = Arc::clone(&stop);
            workers.push(thread::spawn(move || {
                run_threaded_watcher_loop(config, watcher, &sender, &stop);
                let _ = exit_sender.send(());
            }));
        }
        Ok(Self {
            receiver,
            stop,
            workers,
            exited,
        })
    }

    /// Drains up to `max_events` already-delivered events without blocking.
    #[must_use]
    pub fn poll_available_events(&self, max_events: usize) -> Vec<FolderWatcherEvent> {
        let mut events = Vec::new();
        while events.len() < max_events {
            match self.receiver.try_recv() {
                Ok(event) => events.push(event),
                Err(_) => break,
            }
        }
        events
    }

    /// Signals watcher threads to stop, cancels their in-flight synchronous
    /// directory reads, and joins them.
    ///
    /// `CancelSynchronousIo` only cancels an operation that is already in
    /// flight; a worker that was between polls when the cancel landed would
    /// block again on its next `ReadDirectoryChangesW`. The cancel is
    /// therefore retried until every worker has confirmed its exit through
    /// the exit channel.
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let mut remaining = self.workers.len();
        while remaining > 0 {
            for worker in &self.workers {
                cancel_thread_synchronous_io(worker);
            }
            match self.exited.recv_timeout(Duration::from_millis(100)) {
                Ok(()) => remaining -= 1,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}

impl Drop for ThreadedFolderWatcherRuntime {
    fn drop(&mut self) {
        self.stop();
    }
}

impl FolderWatcherRuntime for ThreadedFolderWatcherRuntime {
    fn poll_once(&mut self) -> Vec<FolderWatcherEvent> {
        self.poll_available_events(THREADED_WATCHER_DEFAULT_DRAIN)
    }
}

fn run_threaded_watcher_loop(
    config: WindowsFolderWatcherConfig,
    mut watcher: WindowsFolderWatcherRuntime,
    sender: &mpsc::Sender<FolderWatcherEvent>,
    stop: &AtomicBool,
) {
    while !stop.load(Ordering::SeqCst) {
        let events = watcher.poll_once();
        if stop.load(Ordering::SeqCst) {
            return;
        }
        let mut offline = false;
        for event in events {
            offline = offline || event.kind() == FolderRootWatchEventKind::Offline;
            if sender.send(event).is_err() {
                return;
            }
        }
        if offline {
            // Root unavailable: retry with backoff, reopening the directory
            // handle, and exit promptly once stop is requested.
            loop {
                thread::sleep(THREADED_WATCHER_OFFLINE_RETRY);
                if stop.load(Ordering::SeqCst) {
                    return;
                }
                if let Ok(reopened) = WindowsFolderWatcherRuntime::open(config.clone()) {
                    watcher = reopened;
                    break;
                }
            }
        }
    }
}

#[cfg(windows)]
fn cancel_thread_synchronous_io(worker: &thread::JoinHandle<()>) {
    use std::os::windows::io::AsRawHandle;
    // SAFETY: the raw handle belongs to a live JoinHandle owned by the
    // caller; CancelSynchronousIo only requests cancellation of that
    // thread's in-flight synchronous I/O, and failure (nothing pending to
    // cancel) is intentionally ignored.
    unsafe {
        let _ = watcher_sys::CancelSynchronousIo(worker.as_raw_handle().cast());
    }
}

#[cfg(not(windows))]
fn cancel_thread_synchronous_io(_worker: &thread::JoinHandle<()>) {}

#[cfg(windows)]
struct DirectoryHandle {
    raw: *mut c_void,
}

// SAFETY: the owned directory handle is a process-wide kernel object usable
// from any thread; the wrapper has a single owner and is moved into the
// watcher thread, never shared, so Send is sound.
#[cfg(windows)]
unsafe impl Send for DirectoryHandle {}

#[cfg(windows)]
impl DirectoryHandle {
    fn open(path: &Path) -> Result<Self, WindowsFolderWatcherError> {
        let wide_path = wide_null_path(path, "root_path")?;
        // SAFETY: `wide_path` is NUL-terminated UTF-16 storage that lives for
        // this call. Security attributes, template handle, and OVERLAPPED are
        // null as documented optional parameters. The returned handle is owned
        // by `DirectoryHandle` and closed in Drop.
        let raw = unsafe {
            watcher_sys::CreateFileW(
                wide_path.as_ptr(),
                watcher_sys::FILE_LIST_DIRECTORY,
                watcher_sys::FILE_SHARE_READ
                    | watcher_sys::FILE_SHARE_WRITE
                    | watcher_sys::FILE_SHARE_DELETE,
                null_mut(),
                watcher_sys::OPEN_EXISTING,
                watcher_sys::FILE_FLAG_BACKUP_SEMANTICS,
                null_mut(),
            )
        };
        if raw == watcher_sys::INVALID_HANDLE_VALUE {
            Err(last_watcher_win32_error("CreateFileW"))
        } else {
            Ok(Self { raw })
        }
    }
}

#[cfg(windows)]
impl Drop for DirectoryHandle {
    fn drop(&mut self) {
        // SAFETY: `self.raw` is an owned handle returned by `CreateFileW` and
        // is dropped exactly once by this RAII wrapper.
        unsafe {
            watcher_sys::CloseHandle(self.raw);
        }
    }
}

#[cfg(windows)]
fn wide_null_path(path: &Path, field: &'static str) -> Result<Vec<u16>, WindowsFolderWatcherError> {
    let mut wide = path.as_os_str().encode_wide().collect::<Vec<_>>();
    if wide.contains(&0) {
        return Err(WindowsFolderWatcherError::InvalidWindowsString { field });
    }
    wide.push(0);
    Ok(wide)
}

#[cfg(windows)]
fn last_watcher_win32_error(operation: &'static str) -> WindowsFolderWatcherError {
    // SAFETY: `GetLastError` has no preconditions and only reads thread-local
    // last-error state for the calling thread.
    WindowsFolderWatcherError::Win32 {
        operation,
        code: unsafe { watcher_sys::GetLastError() },
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FolderWatcherPollLimits {
    max_events_per_poll: usize,
}

impl FolderWatcherPollLimits {
    #[must_use]
    pub const fn new(max_events_per_poll: usize) -> Self {
        Self {
            max_events_per_poll,
        }
    }

    #[must_use]
    pub const fn max_events_per_poll(&self) -> usize {
        self.max_events_per_poll
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FolderWatcherPollError {
    InvalidLimit {
        name: &'static str,
        value: usize,
    },
    EventLimitExceeded {
        max_events_per_poll: usize,
        events_polled: usize,
    },
}

impl fmt::Display for FolderWatcherPollError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidLimit { name, .. } => {
                write!(formatter, "{name} must be greater than zero")
            }
            Self::EventLimitExceeded {
                max_events_per_poll,
                events_polled,
            } => write!(
                formatter,
                "folder watcher poll returned {events_polled} events, exceeding limit {max_events_per_poll}"
            ),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FolderWatcherPollReport {
    events_polled: usize,
    responses: Vec<IpcResponse>,
}

impl FolderWatcherPollReport {
    #[must_use]
    pub const fn events_polled(&self) -> usize {
        self.events_polled
    }

    #[must_use]
    pub fn events_applied(&self) -> usize {
        self.responses.len()
    }

    #[must_use]
    pub fn responses(&self) -> &[IpcResponse] {
        &self.responses
    }
}

/// Why a root's whole tree must be re-scanned instead of applying the
/// individual paths the watcher reported.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FullReconcileReason {
    /// The watcher's buffer overflowed, so an unknown number of changes were
    /// never delivered.
    Overflow,
    /// The root became unreachable; anything could have changed while it was
    /// away.
    Offline,
    /// The root came back; its contents may have moved on without us.
    Online,
    /// Windows reports the old and new name of a rename as the same action
    /// kind, so a rename cannot be resolved from the event stream alone.
    RenameAmbiguity,
    /// A reported path did not lie under the configured root, so the batch
    /// cannot be trusted to describe this root.
    PathOutsideRoot,
    /// No configured path is known for the root, so nothing can be validated.
    UnknownRoot,
    /// More events arrived than the poll may carry, so some were dropped.
    MissedEvents,
}

impl FullReconcileReason {
    /// Detail text recorded against the root, explaining the reconcile.
    #[must_use]
    pub const fn detail(self) -> &'static str {
        match self {
            Self::Overflow => "watcher overflow; reconciliation required",
            Self::Offline => "watcher reported folder root unavailable",
            Self::Online => "watcher reported root online; reconciliation required",
            Self::RenameAmbiguity => "rename observed; reconciliation required",
            Self::PathOutsideRoot => {
                "watch event path outside configured root; reconciliation required"
            }
            Self::UnknownRoot => "watch event for unconfigured root; reconciliation required",
            Self::MissedEvents => "watch events were dropped; reconciliation required",
        }
    }
}

/// One validated change inside a configured root.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TargetedChange {
    kind: FolderRootWatchEventKind,
    path: PathBuf,
}

impl TargetedChange {
    #[must_use]
    pub const fn kind(&self) -> FolderRootWatchEventKind {
        self.kind
    }

    #[must_use]
    pub const fn path(&self) -> &PathBuf {
        &self.path
    }
}

/// What a poll's worth of watcher events implies for a single root.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RootWatchOutcome {
    /// Every event validated against the root, deduplicated by kind and path.
    Targeted {
        root_id: String,
        changes: Vec<TargetedChange>,
    },
    /// The batch cannot be applied safely; re-scan the whole root.
    FullReconcile {
        root_id: String,
        reason: FullReconcileReason,
    },
}

impl RootWatchOutcome {
    #[must_use]
    pub fn root_id(&self) -> &str {
        match self {
            Self::Targeted { root_id, .. } | Self::FullReconcile { root_id, .. } => root_id,
        }
    }
}

/// Collapses a poll's watcher events into one outcome per root.
///
/// Duplicate events for the same path collapse to a single change, so a burst
/// of writes to one file no longer costs one service round-trip per event.
/// Anything that makes the batch untrustworthy — an overflow, an offline or
/// online transition, an ambiguous rename, or a path that does not lie under
/// the configured root — escalates that one root to a full reconcile without
/// affecting any other root.
#[must_use]
pub fn coalesce_folder_watch_events(
    events: Vec<FolderWatcherEvent>,
    root_paths: &BTreeMap<String, PathBuf>,
) -> Vec<RootWatchOutcome> {
    // Roots are reported in the order they first appear so the result is
    // deterministic without imposing an unrelated sort.
    let mut order: Vec<String> = Vec::new();
    let mut escalations: BTreeMap<String, FullReconcileReason> = BTreeMap::new();
    let mut targeted: BTreeMap<String, Vec<TargetedChange>> = BTreeMap::new();

    for event in events {
        let root_id = event.root_id().to_owned();
        if !order.iter().any(|seen| seen == &root_id) {
            order.push(root_id.clone());
        }
        if escalations.contains_key(&root_id) {
            // Already escalated: further events cannot narrow the scope.
            continue;
        }

        if let Some(reason) = escalating_reason(event.kind()) {
            escalations.insert(root_id.clone(), reason);
            targeted.remove(&root_id);
            continue;
        }

        let Some(root_path) = root_paths.get(&root_id) else {
            escalations.insert(root_id.clone(), FullReconcileReason::UnknownRoot);
            targeted.remove(&root_id);
            continue;
        };
        if !event.path().starts_with(root_path) {
            escalations.insert(root_id.clone(), FullReconcileReason::PathOutsideRoot);
            targeted.remove(&root_id);
            continue;
        }

        let change = TargetedChange {
            kind: event.kind(),
            path: event.path().clone(),
        };
        let changes = targeted.entry(root_id).or_default();
        if !changes.contains(&change) {
            changes.push(change);
        }
    }

    order
        .into_iter()
        .map(|root_id| match escalations.get(&root_id) {
            Some(reason) => RootWatchOutcome::FullReconcile {
                root_id,
                reason: *reason,
            },
            None => {
                let changes = targeted.remove(&root_id).unwrap_or_default();
                RootWatchOutcome::Targeted { root_id, changes }
            }
        })
        .collect()
}

const fn escalating_reason(kind: FolderRootWatchEventKind) -> Option<FullReconcileReason> {
    match kind {
        FolderRootWatchEventKind::Overflow => Some(FullReconcileReason::Overflow),
        FolderRootWatchEventKind::Offline => Some(FullReconcileReason::Offline),
        FolderRootWatchEventKind::Online => Some(FullReconcileReason::Online),
        FolderRootWatchEventKind::Renamed => Some(FullReconcileReason::RenameAmbiguity),
        FolderRootWatchEventKind::Created
        | FolderRootWatchEventKind::Modified
        | FolderRootWatchEventKind::Removed => None,
    }
}

pub fn dispatch_folder_watcher_poll_once<R>(
    runtime: &mut R,
    service: &ServiceCore,
    identity: ClientIdentity,
    limits: FolderWatcherPollLimits,
) -> Result<FolderWatcherPollReport, FolderWatcherPollError>
where
    R: FolderWatcherRuntime,
{
    if limits.max_events_per_poll() == 0 {
        return Err(FolderWatcherPollError::InvalidLimit {
            name: "max_events_per_poll",
            value: limits.max_events_per_poll(),
        });
    }

    let events = runtime.poll_once();
    let events_polled = events.len();
    let root_paths = service.folder_root_paths();

    // Beyond the limit the batch is truncated, so we know changes were lost.
    // Recover by re-scanning each affected root rather than reporting an
    // error and leaving those roots claiming to be fresh.
    let outcomes = if events_polled > limits.max_events_per_poll() {
        missed_event_outcomes(&events)
    } else {
        coalesce_folder_watch_events(events, &root_paths)
    };

    let responses = outcomes
        .into_iter()
        .flat_map(|outcome| dispatch_root_outcome(service, &identity, outcome))
        .collect();

    Ok(FolderWatcherPollReport {
        events_polled,
        responses,
    })
}

/// One full reconcile per distinct root in the dropped batch, in first-seen
/// order.
fn missed_event_outcomes(events: &[FolderWatcherEvent]) -> Vec<RootWatchOutcome> {
    let mut order: Vec<String> = Vec::new();
    for event in events {
        if !order.iter().any(|seen| seen == event.root_id()) {
            order.push(event.root_id().to_owned());
        }
    }
    order
        .into_iter()
        .map(|root_id| RootWatchOutcome::FullReconcile {
            root_id,
            reason: FullReconcileReason::MissedEvents,
        })
        .collect()
}

fn dispatch_root_outcome(
    service: &ServiceCore,
    identity: &ClientIdentity,
    outcome: RootWatchOutcome,
) -> Vec<IpcResponse> {
    match outcome {
        RootWatchOutcome::Targeted { root_id, changes } => changes
            .into_iter()
            .map(|change| {
                service.handle_request(
                    identity.clone(),
                    IpcRequest::FolderRootWatchEvent {
                        id: root_id.clone(),
                        kind: change.kind(),
                        path: change.path().to_string_lossy().to_string(),
                    },
                )
            })
            .collect(),
        RootWatchOutcome::FullReconcile { root_id, reason } => {
            if reason == FullReconcileReason::Offline {
                service.record_watcher_failure(
                    &root_id,
                    DiagnosticReason::WatcherUnavailable,
                    current_timestamp_ms(),
                );
            }
            vec![service.handle_request(
                identity.clone(),
                IpcRequest::FolderRootWatchEvent {
                    id: root_id,
                    kind: full_reconcile_event_kind(reason),
                    path: String::new(),
                },
            )]
        }
    }
}

fn current_timestamp_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis().try_into().unwrap_or(u64::MAX))
        .unwrap_or(0)
}

/// Maps a reconcile reason onto the existing watch-event vocabulary. No new
/// status channel is introduced: `Overflow` is already the service's
/// "reconciliation required" signal, so every untrustworthy-batch reason
/// reuses it.
const fn full_reconcile_event_kind(reason: FullReconcileReason) -> FolderRootWatchEventKind {
    match reason {
        FullReconcileReason::Offline => FolderRootWatchEventKind::Offline,
        FullReconcileReason::Online => FolderRootWatchEventKind::Online,
        FullReconcileReason::Overflow
        | FullReconcileReason::RenameAmbiguity
        | FullReconcileReason::PathOutsideRoot
        | FullReconcileReason::UnknownRoot
        | FullReconcileReason::MissedEvents => FolderRootWatchEventKind::Overflow,
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FolderReconciliationError {
    InvalidLimit {
        name: &'static str,
        value: u64,
    },
    DueRootLimitExceeded {
        max_roots_per_tick: usize,
        due_roots: usize,
    },
}

impl fmt::Display for FolderReconciliationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidLimit { name, .. } => {
                write!(formatter, "{name} must be greater than zero")
            }
            Self::DueRootLimitExceeded {
                max_roots_per_tick,
                due_roots,
            } => write!(
                formatter,
                "{due_roots} folder roots are due, exceeding per-tick limit {max_roots_per_tick}"
            ),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FolderReconciliationTickLimits {
    max_roots_per_tick: usize,
}

impl FolderReconciliationTickLimits {
    #[must_use]
    pub const fn new(max_roots_per_tick: usize) -> Self {
        Self { max_roots_per_tick }
    }

    #[must_use]
    pub const fn max_roots_per_tick(&self) -> usize {
        self.max_roots_per_tick
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ScheduledFolderRoot {
    id: String,
    next_due_tick: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FolderReconciliationScheduler {
    roots: Vec<ScheduledFolderRoot>,
    interval_ticks: u64,
}

impl FolderReconciliationScheduler {
    #[must_use]
    pub fn new(root_ids: Vec<String>, interval_ticks: u64) -> Self {
        Self::try_new(root_ids, interval_ticks).expect("interval_ticks must be greater than zero")
    }

    pub fn try_new(
        root_ids: Vec<String>,
        interval_ticks: u64,
    ) -> Result<Self, FolderReconciliationError> {
        if interval_ticks == 0 {
            return Err(FolderReconciliationError::InvalidLimit {
                name: "interval_ticks",
                value: interval_ticks,
            });
        }
        Ok(Self {
            roots: root_ids
                .into_iter()
                .map(|id| ScheduledFolderRoot {
                    id,
                    next_due_tick: 0,
                })
                .collect(),
            interval_ticks,
        })
    }

    pub fn next_due_roots(
        &self,
        now_tick: u64,
        max_roots_per_tick: usize,
    ) -> Result<Vec<String>, FolderReconciliationError> {
        if max_roots_per_tick == 0 {
            return Err(FolderReconciliationError::InvalidLimit {
                name: "max_roots_per_tick",
                value: max_roots_per_tick as u64,
            });
        }
        let due = self
            .roots
            .iter()
            .filter(|root| root.next_due_tick <= now_tick)
            .map(|root| root.id.clone())
            .collect::<Vec<_>>();
        if due.len() > max_roots_per_tick {
            return Err(FolderReconciliationError::DueRootLimitExceeded {
                max_roots_per_tick,
                due_roots: due.len(),
            });
        }
        Ok(due)
    }

    pub fn dispatch_due_reconciliations(
        &mut self,
        service: &ServiceCore,
        identity: ClientIdentity,
        now_tick: u64,
        limits: FolderReconciliationTickLimits,
    ) -> Result<FolderReconciliationTickReport, FolderReconciliationError> {
        let due = self.next_due_roots(now_tick, limits.max_roots_per_tick())?;
        let mut responses = Vec::with_capacity(due.len());
        for id in &due {
            responses.push(service.handle_request(
                identity.clone(),
                IpcRequest::FolderRootReconcile {
                    id: id.clone(),
                    force: true,
                },
            ));
        }
        for root in self
            .roots
            .iter_mut()
            .filter(|root| due.iter().any(|id| id == &root.id))
        {
            root.next_due_tick = now_tick.saturating_add(self.interval_ticks);
        }
        Ok(FolderReconciliationTickReport {
            roots_considered: due.len(),
            responses,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FolderReconciliationTickReport {
    roots_considered: usize,
    responses: Vec<IpcResponse>,
}

impl FolderReconciliationTickReport {
    #[must_use]
    pub const fn roots_considered(&self) -> usize {
        self.roots_considered
    }

    #[must_use]
    pub fn roots_dispatched(&self) -> usize {
        self.responses.len()
    }

    #[must_use]
    pub fn responses(&self) -> &[IpcResponse] {
        &self.responses
    }
}

#[derive(Clone, Debug)]
pub struct LiveReplayVolume {
    root: String,
    manifest: SnapshotManifest,
    expected_schema: SnapshotSchemaVersion,
    checkpoint: JournalCheckpoint,
    documents: Vec<SearchDocument>,
}

impl LiveReplayVolume {
    #[must_use]
    pub fn new(
        root: impl Into<String>,
        manifest: SnapshotManifest,
        expected_schema: SnapshotSchemaVersion,
        checkpoint: JournalCheckpoint,
        documents: Vec<SearchDocument>,
    ) -> Self {
        Self {
            root: root.into(),
            manifest,
            expected_schema,
            checkpoint,
            documents,
        }
    }

    #[must_use]
    pub fn root(&self) -> &str {
        &self.root
    }

    #[must_use]
    pub const fn manifest(&self) -> &SnapshotManifest {
        &self.manifest
    }

    #[must_use]
    pub const fn expected_schema(&self) -> SnapshotSchemaVersion {
        self.expected_schema
    }

    #[must_use]
    pub const fn checkpoint(&self) -> &JournalCheckpoint {
        &self.checkpoint
    }

    #[must_use]
    pub fn documents(&self) -> &[SearchDocument] {
        &self.documents
    }

    #[must_use]
    fn advance_to(
        &self,
        generation: SnapshotGeneration,
        checkpoint: JournalCheckpoint,
    ) -> LiveReplayVolume {
        LiveReplayVolume {
            root: self.root.clone(),
            manifest: manifest_for_generation(&self.manifest, generation, checkpoint.clone()),
            expected_schema: self.expected_schema,
            checkpoint,
            documents: self.documents.clone(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LiveReplayTickOutcomeKind {
    Applied,
    UpToDate,
    Dirty,
}

#[derive(Clone, Debug)]
pub struct LiveReplayTickOutcome {
    kind: LiveReplayTickOutcomeKind,
    next_volume: LiveReplayVolume,
    service_state: ServiceState,
}

impl LiveReplayTickOutcome {
    #[must_use]
    pub const fn kind(&self) -> LiveReplayTickOutcomeKind {
        self.kind
    }

    #[must_use]
    pub const fn next_volume(&self) -> &LiveReplayVolume {
        &self.next_volume
    }

    #[must_use]
    pub const fn service_state(&self) -> &ServiceState {
        &self.service_state
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LiveReplayLoopLimits {
    max_ticks: usize,
}

impl LiveReplayLoopLimits {
    #[must_use]
    pub const fn new(max_ticks: usize) -> Self {
        Self { max_ticks }
    }
}

#[derive(Clone, Debug)]
pub struct LiveReplayLoopReport {
    ticks_processed: usize,
    limit_reached: bool,
    last_kind: Option<LiveReplayTickOutcomeKind>,
    volume: LiveReplayVolume,
    service_state: ServiceState,
}

impl LiveReplayLoopReport {
    #[must_use]
    pub const fn ticks_processed(&self) -> usize {
        self.ticks_processed
    }

    #[must_use]
    pub const fn limit_reached(&self) -> bool {
        self.limit_reached
    }

    #[must_use]
    pub const fn last_kind(&self) -> Option<LiveReplayTickOutcomeKind> {
        self.last_kind
    }

    #[must_use]
    pub const fn volume(&self) -> &LiveReplayVolume {
        &self.volume
    }

    #[must_use]
    pub const fn service_state(&self) -> &ServiceState {
        &self.service_state
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LiveReplayError {
    Store(SnapshotStoreError),
    InvalidLimit { name: &'static str, value: usize },
}

impl fmt::Display for LiveReplayError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Store(error) => write!(formatter, "snapshot store error: {error:?}"),
            Self::InvalidLimit { name, .. } => {
                write!(formatter, "{name} must be greater than zero")
            }
        }
    }
}

impl From<SnapshotStoreError> for LiveReplayError {
    fn from(error: SnapshotStoreError) -> Self {
        Self::Store(error)
    }
}

pub fn run_live_replay_tick<F>(
    store: &SnapshotStore,
    volume: &LiveReplayVolume,
    current_journal: &CurrentJournalState,
    target_generation: SnapshotGeneration,
    fetch_batch: F,
) -> Result<LiveReplayTickOutcome, LiveReplayError>
where
    F: FnOnce(JournalReplayRequest) -> JournalReplayBatch,
{
    match plan_journal_replay_from_checkpoint(volume.checkpoint(), current_journal) {
        JournalReplayStartDecision::Dirty(state) => {
            let replay_outcome = JournalReplayCycleOutcome::Dirty(state.clone());
            store.publish_dirty_volume_state_from_replay_outcome(&replay_outcome)?;
            let service_state = dirty_service_state(volume, &state);
            Ok(LiveReplayTickOutcome {
                kind: LiveReplayTickOutcomeKind::Dirty,
                next_volume: volume.clone(),
                service_state,
            })
        }
        JournalReplayStartDecision::UpToDate { checkpoint } => {
            let next_volume = volume.advance_to(volume.manifest().generation(), checkpoint);
            let service_state = fresh_service_state(&next_volume, volume.manifest().generation());
            Ok(LiveReplayTickOutcome {
                kind: LiveReplayTickOutcomeKind::UpToDate,
                next_volume,
                service_state,
            })
        }
        JournalReplayStartDecision::Replay { from_usn, to_usn } => {
            let current = store
                .load_current_snapshot_segments(volume.manifest(), volume.expected_schema())?;
            let fetched = fetch_batch(JournalReplayRequest { from_usn, to_usn });
            let replay_batch = JournalReplayBatch::new(
                fetched.starting_checkpoint().clone(),
                fetched.target_checkpoint().clone(),
                target_generation,
                fetched.records().to_vec(),
            );
            let published = store.publish_replayed_current_snapshot_generation(
                &current,
                volume.expected_schema(),
                &replay_batch,
            )?;
            let checkpoint = replay_batch.target_checkpoint().clone();
            let next_volume =
                volume.advance_to(published.snapshot_generation().generation(), checkpoint);
            let service_state =
                fresh_service_state(&next_volume, published.snapshot_generation().generation());
            Ok(LiveReplayTickOutcome {
                kind: LiveReplayTickOutcomeKind::Applied,
                next_volume,
                service_state,
            })
        }
    }
}

pub fn run_live_replay_loop<N, F>(
    store: &SnapshotStore,
    mut volume: LiveReplayVolume,
    limits: LiveReplayLoopLimits,
    mut next_journal: N,
    mut fetch_batch: F,
) -> Result<LiveReplayLoopReport, LiveReplayError>
where
    N: FnMut(usize, &LiveReplayVolume) -> Option<(CurrentJournalState, SnapshotGeneration)>,
    F: FnMut(JournalReplayRequest) -> JournalReplayBatch,
{
    if limits.max_ticks == 0 {
        return Err(LiveReplayError::InvalidLimit {
            name: "max_ticks",
            value: limits.max_ticks,
        });
    }

    let mut ticks_processed = 0;
    let mut last_kind = None;
    let mut service_state = fresh_service_state(&volume, volume.manifest().generation());

    for tick in 0..limits.max_ticks {
        let Some((current_journal, target_generation)) = next_journal(tick, &volume) else {
            return Ok(LiveReplayLoopReport {
                ticks_processed,
                limit_reached: false,
                last_kind,
                volume,
                service_state,
            });
        };
        let outcome = run_live_replay_tick(
            store,
            &volume,
            &current_journal,
            target_generation,
            &mut fetch_batch,
        )?;
        ticks_processed += 1;
        last_kind = Some(outcome.kind());
        service_state = outcome.service_state().clone();
        volume = outcome.next_volume().clone();

        if outcome.kind() == LiveReplayTickOutcomeKind::Dirty {
            return Ok(LiveReplayLoopReport {
                ticks_processed,
                limit_reached: false,
                last_kind,
                volume,
                service_state,
            });
        }
    }

    Ok(LiveReplayLoopReport {
        ticks_processed,
        limit_reached: true,
        last_kind,
        volume,
        service_state,
    })
}

pub fn fetch_replay_batch_from_usn_journal<F, M>(
    journal: &UsnJournalMetadata,
    starting_checkpoint: JournalCheckpoint,
    target_generation: SnapshotGeneration,
    limits: UsnJournalReadLimits,
    read_batch: F,
    mut map_record: M,
) -> Result<JournalReplayBatch, UsnJournalReadError>
where
    F: FnMut(&UsnJournalReadOptions) -> Result<UsnJournalReadBatch, UsnJournalReadError>,
    M: FnMut(&UsnRecord, UsnJournalChangeKind) -> Option<ffinder_core_model::JournalReplayRecord>,
{
    let read = collect_usn_journal_read_batches(
        UsnJournalReadOptions::from_start_usn(journal, starting_checkpoint.next_usn()),
        limits,
        read_batch,
    )?;
    let records = read
        .records
        .iter()
        .filter_map(|record| map_record(record, classify_usn_journal_change(record.reason)))
        .collect();
    let target_checkpoint = JournalCheckpoint::new(
        starting_checkpoint.volume_key().clone(),
        starting_checkpoint.journal_id(),
        read.next_usn,
    );
    Ok(JournalReplayBatch::new(
        starting_checkpoint,
        target_checkpoint,
        target_generation,
        records,
    ))
}

fn fresh_service_state(volume: &LiveReplayVolume, generation: SnapshotGeneration) -> ServiceState {
    ServiceState::with_volume_statuses(
        Some(generation),
        ServiceHealth::Ready,
        vec![VolumeStatus::fresh(volume.root().to_owned())],
        volume.documents().to_vec(),
    )
}

fn dirty_service_state(volume: &LiveReplayVolume, state: &DirtyVolumeState) -> ServiceState {
    let (freshness, reason) = match state.reason() {
        DirtyVolumeReason::RebuildRequired => (
            VolumeFreshness::RebuildRequired,
            "journal mismatch requires rebuild",
        ),
        DirtyVolumeReason::UntrustedCheckpoint => (
            VolumeFreshness::Dirty,
            "journal checkpoint is outside retained range",
        ),
    };
    ServiceState::with_volume_statuses(
        Some(volume.manifest().generation()),
        ServiceHealth::RebuildRequired,
        vec![VolumeStatus::dirty(
            volume.root().to_owned(),
            freshness,
            reason,
        )],
        volume.documents().to_vec(),
    )
}

fn manifest_for_generation(
    manifest: &SnapshotManifest,
    generation: SnapshotGeneration,
    checkpoint: JournalCheckpoint,
) -> SnapshotManifest {
    let segments = manifest
        .segments()
        .iter()
        .map(|segment| {
            SnapshotManifestSegment::new(
                SnapshotSegmentDescriptor::new(
                    segment.descriptor().kind(),
                    generation,
                    segment.descriptor().format_version(),
                ),
                segment.logical_name(),
            )
        })
        .collect();
    SnapshotManifest::with_segments(
        manifest.schema_version(),
        generation,
        segments,
        vec![checkpoint],
    )
}

#[cfg(windows)]
mod watcher_sys {
    use std::ffi::c_void;

    pub const INVALID_HANDLE_VALUE: *mut c_void = -1_isize as *mut c_void;
    pub const FILE_LIST_DIRECTORY: u32 = 0x0000_0001;
    pub const FILE_SHARE_READ: u32 = 0x0000_0001;
    pub const FILE_SHARE_WRITE: u32 = 0x0000_0002;
    pub const FILE_SHARE_DELETE: u32 = 0x0000_0004;
    pub const OPEN_EXISTING: u32 = 0x0000_0003;
    pub const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    pub const FILE_NOTIFY_CHANGE_FILE_NAME: u32 = 0x0000_0001;
    pub const FILE_NOTIFY_CHANGE_DIR_NAME: u32 = 0x0000_0002;
    pub const FILE_NOTIFY_CHANGE_SIZE: u32 = 0x0000_0008;
    pub const FILE_NOTIFY_CHANGE_LAST_WRITE: u32 = 0x0000_0010;

    pub type LpoverlappedCompletionRoutine =
        Option<unsafe extern "system" fn(u32, u32, *mut c_void)>;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub fn CreateFileW(
            lpFileName: *const u16,
            dwDesiredAccess: u32,
            dwShareMode: u32,
            lpSecurityAttributes: *mut c_void,
            dwCreationDisposition: u32,
            dwFlagsAndAttributes: u32,
            hTemplateFile: *mut c_void,
        ) -> *mut c_void;
        pub fn ReadDirectoryChangesW(
            hDirectory: *mut c_void,
            lpBuffer: *mut c_void,
            nBufferLength: u32,
            bWatchSubtree: i32,
            dwNotifyFilter: u32,
            lpBytesReturned: *mut u32,
            lpOverlapped: *mut c_void,
            lpCompletionRoutine: LpoverlappedCompletionRoutine,
        ) -> i32;
        pub fn CloseHandle(hObject: *mut c_void) -> i32;
        pub fn GetLastError() -> u32;
        pub fn CancelSynchronousIo(hThread: *mut c_void) -> i32;
    }
}
