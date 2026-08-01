//! Privacy-safe, bounded, persisted operational-health diagnostics.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

const HEALTH_TIMELINE_HEADER: &str = "FFINDER-HEALTH-TIMELINE\t1";
pub const MAX_HEALTH_EVENTS: usize = 256;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DiagnosticEventKind {
    ServiceStarted,
    ServiceStopped,
    IpcDenied,
    WatcherFailed,
    ReconciliationSucceeded,
    ReconciliationFailed,
    PortableChildRestarted,
}

impl DiagnosticEventKind {
    fn as_text(self) -> &'static str {
        match self {
            Self::ServiceStarted => "service_started",
            Self::ServiceStopped => "service_stopped",
            Self::IpcDenied => "ipc_denied",
            Self::WatcherFailed => "watcher_failed",
            Self::ReconciliationSucceeded => "reconciliation_succeeded",
            Self::ReconciliationFailed => "reconciliation_failed",
            Self::PortableChildRestarted => "portable_child_restarted",
        }
    }

    fn from_text(value: &str) -> Result<Self, HealthTimelineStoreError> {
        match value {
            "service_started" => Ok(Self::ServiceStarted),
            "service_stopped" => Ok(Self::ServiceStopped),
            "ipc_denied" => Ok(Self::IpcDenied),
            "watcher_failed" => Ok(Self::WatcherFailed),
            "reconciliation_succeeded" => Ok(Self::ReconciliationSucceeded),
            "reconciliation_failed" => Ok(Self::ReconciliationFailed),
            "portable_child_restarted" => Ok(Self::PortableChildRestarted),
            _ => Err(HealthTimelineStoreError::InvalidRecord),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DiagnosticSubject {
    Service,
    FolderRoot(String),
    PortableChild,
}

impl DiagnosticSubject {
    #[must_use]
    pub fn folder_root(root_id: impl Into<String>) -> Self {
        Self::FolderRoot(root_id.into())
    }

    fn to_fields(&self) -> Result<(&'static str, String), HealthTimelineStoreError> {
        match self {
            Self::Service => Ok(("service", String::new())),
            Self::FolderRoot(root_id) => {
                validate_root_id(root_id)?;
                Ok(("folder_root", escape_field(root_id)))
            }
            Self::PortableChild => Ok(("portable_child", String::new())),
        }
    }

    fn from_fields(kind: &str, value: &str) -> Result<Self, HealthTimelineStoreError> {
        match kind {
            "service" if value.is_empty() => Ok(Self::Service),
            "folder_root" => {
                let root_id = unescape_field(value)?;
                validate_root_id(&root_id)?;
                Ok(Self::FolderRoot(root_id))
            }
            "portable_child" if value.is_empty() => Ok(Self::PortableChild),
            _ => Err(HealthTimelineStoreError::InvalidRecord),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DiagnosticReason {
    None,
    AccessDenied,
    WatcherUnavailable,
    ReconciliationFailed,
}

impl DiagnosticReason {
    fn as_text(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::AccessDenied => "access_denied",
            Self::WatcherUnavailable => "watcher_unavailable",
            Self::ReconciliationFailed => "reconciliation_failed",
        }
    }

    fn from_text(value: &str) -> Result<Self, HealthTimelineStoreError> {
        match value {
            "none" => Ok(Self::None),
            "access_denied" => Ok(Self::AccessDenied),
            "watcher_unavailable" => Ok(Self::WatcherUnavailable),
            "reconciliation_failed" => Ok(Self::ReconciliationFailed),
            _ => Err(HealthTimelineStoreError::InvalidRecord),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DiagnosticEvent {
    timestamp_ms: u64,
    kind: DiagnosticEventKind,
    subject: DiagnosticSubject,
    reason: DiagnosticReason,
}

impl DiagnosticEvent {
    #[must_use]
    pub const fn service_started(timestamp_ms: u64) -> Self {
        Self::new(
            timestamp_ms,
            DiagnosticEventKind::ServiceStarted,
            DiagnosticSubject::Service,
            DiagnosticReason::None,
        )
    }

    #[must_use]
    pub const fn service_stopped(timestamp_ms: u64) -> Self {
        Self::new(
            timestamp_ms,
            DiagnosticEventKind::ServiceStopped,
            DiagnosticSubject::Service,
            DiagnosticReason::None,
        )
    }

    #[must_use]
    pub const fn ipc_denied(timestamp_ms: u64) -> Self {
        Self::new(
            timestamp_ms,
            DiagnosticEventKind::IpcDenied,
            DiagnosticSubject::Service,
            DiagnosticReason::AccessDenied,
        )
    }

    #[must_use]
    pub fn watcher_failed(
        root_id: impl Into<String>,
        reason: DiagnosticReason,
        timestamp_ms: u64,
    ) -> Self {
        Self::new(
            timestamp_ms,
            DiagnosticEventKind::WatcherFailed,
            DiagnosticSubject::folder_root(root_id),
            reason,
        )
    }

    #[must_use]
    pub fn reconciliation_succeeded(root_id: impl Into<String>, timestamp_ms: u64) -> Self {
        Self::new(
            timestamp_ms,
            DiagnosticEventKind::ReconciliationSucceeded,
            DiagnosticSubject::folder_root(root_id),
            DiagnosticReason::None,
        )
    }

    #[must_use]
    pub fn reconciliation_failed(
        root_id: impl Into<String>,
        reason: DiagnosticReason,
        timestamp_ms: u64,
    ) -> Self {
        Self::new(
            timestamp_ms,
            DiagnosticEventKind::ReconciliationFailed,
            DiagnosticSubject::folder_root(root_id),
            reason,
        )
    }

    #[must_use]
    pub const fn portable_child_restarted(timestamp_ms: u64) -> Self {
        Self::new(
            timestamp_ms,
            DiagnosticEventKind::PortableChildRestarted,
            DiagnosticSubject::PortableChild,
            DiagnosticReason::None,
        )
    }

    #[must_use]
    pub const fn new(
        timestamp_ms: u64,
        kind: DiagnosticEventKind,
        subject: DiagnosticSubject,
        reason: DiagnosticReason,
    ) -> Self {
        Self {
            timestamp_ms,
            kind,
            subject,
            reason,
        }
    }

    #[must_use]
    pub const fn timestamp_ms(&self) -> u64 {
        self.timestamp_ms
    }

    #[must_use]
    pub const fn kind(&self) -> DiagnosticEventKind {
        self.kind
    }

    #[must_use]
    pub const fn subject(&self) -> &DiagnosticSubject {
        &self.subject
    }

    #[must_use]
    pub const fn reason(&self) -> DiagnosticReason {
        self.reason
    }

    #[must_use]
    pub const fn is_service_started(&self) -> bool {
        matches!(self.kind, DiagnosticEventKind::ServiceStarted)
    }

    #[must_use]
    pub const fn is_service_stopped(&self) -> bool {
        matches!(self.kind, DiagnosticEventKind::ServiceStopped)
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct HealthTimeline {
    events: Vec<DiagnosticEvent>,
    successful_reconciles: BTreeMap<String, u64>,
}

impl HealthTimeline {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record(&mut self, event: DiagnosticEvent) {
        self.events.push(event);
        let overflow = self.events.len().saturating_sub(MAX_HEALTH_EVENTS);
        self.events.drain(..overflow);
    }

    pub fn mark_reconcile_succeeded(&mut self, root_id: impl Into<String>, timestamp_ms: u64) {
        let root_id = root_id.into();
        self.record(DiagnosticEvent::reconciliation_succeeded(
            root_id.clone(),
            timestamp_ms,
        ));
        self.successful_reconciles.insert(root_id, timestamp_ms);
    }

    #[must_use]
    pub fn events(&self) -> &[DiagnosticEvent] {
        &self.events
    }

    #[must_use]
    pub fn last_successful_reconcile_ms(&self, root_id: &str) -> Option<u64> {
        self.successful_reconciles.get(root_id).copied()
    }

    #[must_use]
    pub fn successful_reconciles(&self) -> &BTreeMap<String, u64> {
        &self.successful_reconciles
    }
}

pub struct HealthTimelineStore;

impl HealthTimelineStore {
    pub fn load(path: impl AsRef<Path>) -> Result<HealthTimeline, HealthTimelineStoreError> {
        let path = path.as_ref();
        let input = match fs::read_to_string(path) {
            Ok(input) => input,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(HealthTimeline::new());
            }
            Err(error) => return Err(HealthTimelineStoreError::Io(error)),
        };
        decode_timeline(&input)
    }

    pub fn save_atomic(
        path: impl AsRef<Path>,
        timeline: &HealthTimeline,
    ) -> Result<(), HealthTimelineStoreError> {
        let path = path.as_ref();
        let encoded = encode_timeline(timeline)?;
        let temporary = temporary_sibling_path(path)?;
        let write_result = write_temporary_file(&temporary, encoded.as_bytes());
        if let Err(error) = write_result {
            let _ = fs::remove_file(&temporary);
            return Err(HealthTimelineStoreError::Io(error));
        }

        if let Err(error) = fs::rename(&temporary, path) {
            let _ = fs::remove_file(&temporary);
            return Err(HealthTimelineStoreError::Io(error));
        }
        Ok(())
    }
}

#[derive(Debug)]
pub enum HealthTimelineStoreError {
    Io(io::Error),
    MissingHeader,
    UnsupportedHeader,
    InvalidRecord,
    InvalidEscape,
    InvalidRootId,
}

impl fmt::Display for HealthTimelineStoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "health timeline I/O error: {error}"),
            Self::MissingHeader => write!(f, "missing health timeline header"),
            Self::UnsupportedHeader => write!(f, "unsupported health timeline header"),
            Self::InvalidRecord => write!(f, "invalid health timeline record"),
            Self::InvalidEscape => write!(f, "invalid health timeline escape"),
            Self::InvalidRootId => write!(f, "invalid health timeline root identifier"),
        }
    }
}

impl Error for HealthTimelineStoreError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

fn encode_timeline(timeline: &HealthTimeline) -> Result<String, HealthTimelineStoreError> {
    let mut output = String::from(HEALTH_TIMELINE_HEADER);
    output.push('\n');
    for event in timeline.events() {
        let (subject_kind, subject_value) = event.subject.to_fields()?;
        output.push_str("event\t");
        output.push_str(&event.timestamp_ms.to_string());
        output.push('\t');
        output.push_str(event.kind.as_text());
        output.push('\t');
        output.push_str(subject_kind);
        output.push('\t');
        output.push_str(&subject_value);
        output.push('\t');
        output.push_str(event.reason.as_text());
        output.push('\n');
    }
    for (root_id, timestamp_ms) in timeline.successful_reconciles() {
        validate_root_id(root_id)?;
        output.push_str("reconcile\t");
        output.push_str(&escape_field(root_id));
        output.push('\t');
        output.push_str(&timestamp_ms.to_string());
        output.push('\n');
    }
    Ok(output)
}

fn decode_timeline(input: &str) -> Result<HealthTimeline, HealthTimelineStoreError> {
    let mut lines = input.lines();
    match lines.next() {
        None => return Err(HealthTimelineStoreError::MissingHeader),
        Some(HEALTH_TIMELINE_HEADER) => {}
        Some(_) => return Err(HealthTimelineStoreError::UnsupportedHeader),
    }

    let mut timeline = HealthTimeline::new();
    for line in lines {
        let fields: Vec<&str> = line.split('\t').collect();
        match fields.as_slice() {
            [
                "event",
                timestamp_ms,
                kind,
                subject_kind,
                subject_value,
                reason,
            ] => {
                if timeline.events.len() == MAX_HEALTH_EVENTS {
                    return Err(HealthTimelineStoreError::InvalidRecord);
                }
                timeline.record(DiagnosticEvent::new(
                    timestamp_ms
                        .parse::<u64>()
                        .map_err(|_| HealthTimelineStoreError::InvalidRecord)?,
                    DiagnosticEventKind::from_text(kind)?,
                    DiagnosticSubject::from_fields(subject_kind, subject_value)?,
                    DiagnosticReason::from_text(reason)?,
                ));
            }
            ["reconcile", root_id, timestamp_ms] => {
                let root_id = unescape_field(root_id)?;
                validate_root_id(&root_id)?;
                if timeline
                    .successful_reconciles
                    .insert(
                        root_id,
                        timestamp_ms
                            .parse::<u64>()
                            .map_err(|_| HealthTimelineStoreError::InvalidRecord)?,
                    )
                    .is_some()
                {
                    return Err(HealthTimelineStoreError::InvalidRecord);
                }
            }
            _ => return Err(HealthTimelineStoreError::InvalidRecord),
        }
    }
    Ok(timeline)
}

fn validate_root_id(root_id: &str) -> Result<(), HealthTimelineStoreError> {
    if root_id.is_empty()
        || root_id.chars().any(|character| {
            character.is_whitespace() || matches!(character, '/' | '\\' | ':' | '\0')
        })
    {
        return Err(HealthTimelineStoreError::InvalidRootId);
    }
    Ok(())
}

fn escape_field(value: &str) -> String {
    value
        .replace('%', "%25")
        .replace('\t', "%09")
        .replace('\n', "%0A")
        .replace('\r', "%0D")
}

fn unescape_field(value: &str) -> Result<String, HealthTimelineStoreError> {
    let mut output = String::new();
    let mut characters = value.chars();
    while let Some(character) = characters.next() {
        if character != '%' {
            output.push(character);
            continue;
        }
        let high = characters
            .next()
            .ok_or(HealthTimelineStoreError::InvalidEscape)?;
        let low = characters
            .next()
            .ok_or(HealthTimelineStoreError::InvalidEscape)?;
        match (high, low) {
            ('2', '5') => output.push('%'),
            ('0', '9') => output.push('\t'),
            ('0', 'A') => output.push('\n'),
            ('0', 'D') => output.push('\r'),
            _ => return Err(HealthTimelineStoreError::InvalidEscape),
        }
    }
    Ok(output)
}

fn temporary_sibling_path(path: &Path) -> Result<PathBuf, HealthTimelineStoreError> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or(HealthTimelineStoreError::InvalidRecord)?;
    for attempt in 0..128 {
        let temporary = parent.join(format!(
            ".{file_name}.{}.{}.tmp",
            std::process::id(),
            attempt
        ));
        if !temporary.exists() {
            return Ok(temporary);
        }
    }
    Err(HealthTimelineStoreError::Io(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "unable to allocate health timeline temporary file",
    )))
}

fn write_temporary_file(path: &Path, contents: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(contents)?;
    file.sync_all()
}
