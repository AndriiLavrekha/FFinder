use ffinder_core_model::FileKey;
use ffinder_winfs_usn::{
    BoundedUsnEnumeration, DriveRoot, PathEntry, PathTable, UsnEnumerationError,
    UsnEnumerationLimits, UsnEnumerationOptions, UsnJournalMetadata, VolumeDiscoveryError,
    collect_usn_enumeration_batches, enumerate_usn_data_batch, open_volume_handle,
    query_usn_journal, query_volume_filesystem,
};

const NTFS_ROOT_MFT_ENTRY_INDEX: u64 = 5;
const NTFS_MFT_ENTRY_INDEX_MASK: u64 = 0x0000_FFFF_FFFF_FFFF;
const NTFS_ROOT_FILE_REFERENCE: FileKey = FileKey::Ntfs64(NTFS_ROOT_MFT_ENTRY_INDEX);
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
const PHASE01_SCAN_MAX_BATCHES: usize = 4;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CliCommand {
    Scan { root: DriveRoot },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CliError {
    exit_code: i32,
    message: String,
}

impl CliError {
    #[must_use]
    pub fn usage(message: impl Into<String>) -> Self {
        Self {
            exit_code: 2,
            message: message.into(),
        }
    }

    #[must_use]
    pub fn scan_failed(message: impl Into<String>) -> Self {
        Self {
            exit_code: 1,
            message: message.into(),
        }
    }

    #[must_use]
    pub const fn exit_code(&self) -> i32 {
        self.exit_code
    }

    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CliOutcome {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScanSnapshot {
    pub filesystem_name: String,
    pub supports_usn_journal_flag: bool,
    pub journal: UsnJournalMetadata,
    pub limits: UsnEnumerationLimits,
    pub enumeration: BoundedUsnEnumeration,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct PathSummary {
    entries: usize,
    resolved: usize,
    unresolved: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct RecordKindSummary {
    directories: usize,
    files: usize,
}

pub fn parse_args<I, S>(args: I) -> Result<CliCommand, CliError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let args: Vec<String> = args
        .into_iter()
        .map(|arg| arg.as_ref().to_string())
        .collect();

    match args.get(1).map(String::as_str) {
        Some("scan") => {
            let root = args.get(2).ok_or_else(|| CliError::usage(scan_usage()))?;
            if args.len() > 3 {
                return Err(CliError::usage(scan_usage()));
            }

            let root = DriveRoot::new(root).map_err(|_| {
                CliError::usage("invalid drive root; usage: ffinder scan <drive-root>")
            })?;
            Ok(CliCommand::Scan { root })
        }
        _ => Err(CliError::usage(scan_usage())),
    }
}

pub fn run_with<I, S, F>(args: I, scan: F) -> CliOutcome
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
    F: FnOnce(&DriveRoot) -> Result<ScanSnapshot, CliError>,
{
    match parse_args(args) {
        Ok(CliCommand::Scan { root }) => match scan(&root) {
            Ok(snapshot) => CliOutcome {
                exit_code: 0,
                stdout: render_scan_report(&root, &snapshot),
                stderr: String::new(),
            },
            Err(error) => error_outcome(error),
        },
        Err(error) => error_outcome(error),
    }
}

pub fn run(args: impl IntoIterator<Item = String>) -> CliOutcome {
    run_with(args, scan_drive_once)
}

pub fn scan_drive_once(root: &DriveRoot) -> Result<ScanSnapshot, CliError> {
    let filesystem =
        query_volume_filesystem(root).map_err(|error| volume_error("query filesystem", error))?;

    if !filesystem.is_ntfs() {
        return Err(CliError::scan_failed(format!(
            "unsupported filesystem for Phase 01 scan: {} is not NTFS",
            filesystem.name()
        )));
    }

    let handle =
        open_volume_handle(root).map_err(|error| volume_error("open volume handle", error))?;
    let journal =
        query_usn_journal(&handle).map_err(|error| volume_error("query USN journal", error))?;
    let options = UsnEnumerationOptions::initial(&journal);
    let limits = UsnEnumerationLimits::new(PHASE01_SCAN_MAX_BATCHES);
    let enumeration = collect_usn_enumeration_batches(options, limits, |options| {
        enumerate_usn_data_batch(&handle, options)
    })
    .map_err(|error| enumeration_error("enumerate USN data", error))?;

    Ok(ScanSnapshot {
        filesystem_name: filesystem.name().to_string(),
        supports_usn_journal_flag: filesystem.supports_usn_journal(),
        journal,
        limits,
        enumeration,
    })
}

fn render_scan_report(root: &DriveRoot, snapshot: &ScanSnapshot) -> String {
    let record_summary = summarize_record_kinds(&snapshot.enumeration);
    let path_summary = summarize_path_handoff(root, &snapshot.enumeration);
    let mode = if snapshot.limits.max_batches == 1 {
        "phase01-one-batch"
    } else {
        "phase01-bounded-multi-batch"
    };

    format!(
        concat!(
            "status=ok\n",
            "command=scan\n",
            "root={root}\n",
            "mode={mode}\n",
            "filesystem={filesystem}\n",
            "supports_usn_journal_flag={supports_usn_journal_flag}\n",
            "journal_next_usn={journal_next_usn}\n",
            "max_batches={max_batches}\n",
            "batches_processed={batches_processed}\n",
            "records={records}\n",
            "directories={directories}\n",
            "files={files}\n",
            "continuation_file_reference_number={continuation}\n",
            "has_more_data={has_more_data}\n",
            "limit_reached={limit_reached}\n",
            "path_entries={path_entries}\n",
            "paths_resolved={paths_resolved}\n",
            "paths_unresolved={paths_unresolved}\n",
            "notice=bounded Phase 01 enumeration only; not production indexing\n"
        ),
        root = root.as_str(),
        mode = mode,
        filesystem = snapshot.filesystem_name,
        supports_usn_journal_flag = snapshot.supports_usn_journal_flag,
        journal_next_usn = snapshot.journal.snapshot_high_usn(),
        max_batches = snapshot.limits.max_batches,
        batches_processed = snapshot.enumeration.batches_processed,
        records = snapshot.enumeration.records.len(),
        directories = record_summary.directories,
        files = record_summary.files,
        continuation = snapshot.enumeration.continuation_file_reference_number,
        has_more_data = snapshot.enumeration.has_more_data,
        limit_reached = snapshot.enumeration.limit_reached,
        path_entries = path_summary.entries,
        paths_resolved = path_summary.resolved,
        paths_unresolved = path_summary.unresolved,
    )
}

fn summarize_record_kinds(enumeration: &BoundedUsnEnumeration) -> RecordKindSummary {
    let directories = enumeration
        .records
        .iter()
        .filter(|record| record.file_attributes & FILE_ATTRIBUTE_DIRECTORY != 0)
        .count();

    RecordKindSummary {
        directories,
        files: enumeration.records.len() - directories,
    }
}

fn summarize_path_handoff(root: &DriveRoot, enumeration: &BoundedUsnEnumeration) -> PathSummary {
    let mut table = PathTable::new(infer_ntfs_root_anchor(enumeration));
    for record in &enumeration.records {
        table.insert(PathEntry::new(
            record.file_key,
            record.parent_key,
            record.name.clone(),
        ));
    }

    let mut resolved = 0;
    let mut unresolved = 0;
    let volume_prefix = format!("{}:", root.drive_letter());

    for record in &enumeration.records {
        match table.reconstruct_absolute_path(&volume_prefix, record.file_key) {
            Ok(_) => resolved += 1,
            Err(_) => unresolved += 1,
        }
    }

    PathSummary {
        entries: enumeration.records.len(),
        resolved,
        unresolved,
    }
}

fn infer_ntfs_root_anchor(enumeration: &BoundedUsnEnumeration) -> FileKey {
    enumeration
        .records
        .iter()
        .find_map(|record| ntfs_root_reference(record.file_key))
        .or_else(|| {
            enumeration
                .records
                .iter()
                .find_map(|record| ntfs_root_reference(record.parent_key))
        })
        .unwrap_or(NTFS_ROOT_FILE_REFERENCE)
}

fn ntfs_root_reference(key: FileKey) -> Option<FileKey> {
    match key {
        FileKey::Ntfs64(reference)
            if reference & NTFS_MFT_ENTRY_INDEX_MASK == NTFS_ROOT_MFT_ENTRY_INDEX =>
        {
            Some(key)
        }
        FileKey::Ntfs64(_) | FileKey::Refs128(_) | FileKey::FileId128(_) => None,
    }
}

fn error_outcome(error: CliError) -> CliOutcome {
    CliOutcome {
        exit_code: error.exit_code,
        stdout: String::new(),
        stderr: format!("status=error\nmessage={}\n", error.message),
    }
}

fn scan_usage() -> &'static str {
    "usage: ffinder scan <drive-root>"
}

fn volume_error(operation: &str, error: VolumeDiscoveryError) -> CliError {
    CliError::scan_failed(format!(
        "{operation} failed: {}",
        describe_volume_error(error)
    ))
}

fn enumeration_error(operation: &str, error: UsnEnumerationError) -> CliError {
    match error {
        UsnEnumerationError::Boundary(error) => volume_error(operation, error),
        UsnEnumerationError::MalformedResponse { actual, minimum } => CliError::scan_failed(
            format!("{operation} failed: malformed response, got {actual} bytes, need {minimum}"),
        ),
        UsnEnumerationError::MalformedRecord { offset, source } => CliError::scan_failed(format!(
            "{operation} failed: malformed USN record at response offset {offset}: {source:?}"
        )),
        UsnEnumerationError::InvalidLimit { name, value } => CliError::scan_failed(format!(
            "{operation} failed: invalid enumeration limit {name}={value}"
        )),
    }
}

fn describe_volume_error(error: VolumeDiscoveryError) -> String {
    match error {
        VolumeDiscoveryError::UnsupportedPlatform => {
            "scan is only available on Windows".to_string()
        }
        VolumeDiscoveryError::InvalidDriveRoot(_) => "invalid drive root".to_string(),
        VolumeDiscoveryError::BufferTooSmall {
            required, actual, ..
        } => {
            format!("buffer too small, got {actual} bytes, need {required}")
        }
        VolumeDiscoveryError::InvalidUtf16 { .. } => {
            "Windows returned invalid UTF-16 text".to_string()
        }
        VolumeDiscoveryError::AccessDenied { code, .. } => {
            format!("access denied (Win32 {code}); administrator/elevation may be required")
        }
        VolumeDiscoveryError::SharingViolation { code, .. } => {
            format!("sharing violation (Win32 {code})")
        }
        VolumeDiscoveryError::OfflineOrNotReady { code, .. } => {
            format!("volume is offline or not ready (Win32 {code})")
        }
        VolumeDiscoveryError::InvalidHandle { code, .. } => {
            format!("invalid volume handle (Win32 {code})")
        }
        VolumeDiscoveryError::JournalUnavailable { code, .. } => {
            format!("USN journal is unavailable (Win32 {code})")
        }
        VolumeDiscoveryError::UnexpectedWin32 { code, .. } => {
            format!("unexpected Windows error (Win32 {code})")
        }
    }
}
