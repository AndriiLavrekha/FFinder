use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::{env, fs, path::Path};

use ffinder_alpha_triage::{AlphaIssue, AlphaIssueCategory, AlphaIssueSeverity, AlphaTriageReport};
use ffinder_core_model::{FileKey, SnapshotGeneration};
use ffinder_diagnostics::{
    DiagnosticEventKind, DiagnosticReason, DiagnosticSubject, HealthTimeline,
};
use ffinder_ipc::{
    CURRENT_PROTOCOL_VERSION, CancelRequest, ClientIdentity, FolderRootFreshness, FolderRootStatus,
    IpcErrorCode, IpcRequest, IpcResponse, NamedPipeName, NamedPipeTransport, PageSpec,
    PipeTransportError, PipeTransportErrorCode, RebuildRequest, SearchRequest, ServiceHealth,
    StatusResponse, VolumeFreshness, VolumeStatus,
};
use ffinder_query_engine::SearchResultRow;
use ffinder_query_engine::SearchResultSource;
use ffinder_user_profile::{
    Bookmark, FileListEntry, FileListExport, SavedFilter, UserProfile, UserProfileSettings,
    default_profile_path,
};
use ffinder_v1_regression::{V1RegressionSuiteReport, run_v1_regression_suite};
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
const DEFAULT_SEARCH_LIMIT: usize = 50;
const DEFAULT_PROFILE_HISTORY_LIMIT: usize = 50;
const DEFAULT_SERVICE_PIPE_SEGMENT: &str = "ffinder-service";
const DEFAULT_CLI_CANCELLATION_ID: &str = "cli-search-1";
const MAX_DIAGNOSTIC_LOG_BYTES: u64 = 1024 * 1024;

pub const EXIT_SUCCESS: i32 = 0;
pub const EXIT_INTERNAL_ERROR: i32 = 1;
pub const EXIT_USAGE: i32 = 2;
pub const EXIT_SERVICE_UNAVAILABLE: i32 = 3;
pub const EXIT_INVALID_QUERY: i32 = 4;
pub const EXIT_NO_RESULTS: i32 = 5;
pub const EXIT_PERMISSION_DENIED: i32 = 6;
pub const EXIT_CANCELLED: i32 = 7;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CliCommand {
    Scan {
        root: DriveRoot,
    },
    Status {
        output: OutputMode,
    },
    Volumes {
        output: OutputMode,
    },
    Folders {
        output: OutputMode,
    },
    FolderAdd {
        id: String,
        path: String,
        output: OutputMode,
    },
    FolderRemove {
        id: String,
        output: OutputMode,
    },
    FolderRebuild {
        id: String,
        force: bool,
        output: OutputMode,
    },
    DiagnosticsCollect {
        output: OutputMode,
    },
    DiagnosticsRepairPlan {
        output: OutputMode,
    },
    DiagnosticsBundle {
        output_dir: String,
        include_logs: Vec<String>,
        output: OutputMode,
    },
    AlphaTriageSummarize {
        issues: Vec<AlphaIssue>,
        output: OutputMode,
    },
    V1RegressionCheck {
        output: OutputMode,
    },
    Search {
        query: String,
        output: OutputMode,
        limit: usize,
        offset: usize,
        timeout_ms: Option<u64>,
    },
    Rebuild {
        target: String,
        force: bool,
        output: OutputMode,
    },
    ProfileShow {
        profile_path: String,
        output: OutputMode,
    },
    ProfileDefaultPath {
        local_app_data: Option<String>,
        output: OutputMode,
    },
    ProfileRecordSearch {
        profile_path: String,
        query: String,
        history_limit: usize,
        output: OutputMode,
    },
    ProfileAddFilter {
        profile_path: String,
        name: String,
        query: String,
        output: OutputMode,
    },
    ProfileAddBookmark {
        profile_path: String,
        name: String,
        path: String,
        output: OutputMode,
    },
    FileListExport {
        output_path: String,
        paths: Vec<String>,
        source: String,
        output: OutputMode,
    },
    FileListImport {
        input_path: String,
        output: OutputMode,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OutputMode {
    Human,
    Json,
    Csv,
    Paths,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CliServiceError {
    ServiceUnavailable { message: String },
    TimedOut { cancellation_id: String },
    Transport { message: String },
}

impl CliServiceError {
    #[must_use]
    pub fn service_unavailable(message: impl Into<String>) -> Self {
        Self::ServiceUnavailable {
            message: message.into(),
        }
    }

    #[must_use]
    pub fn timed_out(cancellation_id: impl Into<String>) -> Self {
        Self::TimedOut {
            cancellation_id: cancellation_id.into(),
        }
    }

    #[must_use]
    pub fn transport(message: impl Into<String>) -> Self {
        Self::Transport {
            message: message.into(),
        }
    }
}

pub trait CliIpcClient {
    fn send(&mut self, request: IpcRequest) -> Result<IpcResponse, CliServiceError>;
}

pub trait CliCancellationSignal {
    fn cancellation_id(&self) -> Option<&str>;
    fn is_cancelled(&self) -> bool;
}

pub struct NoCancellationSignal;

impl CliCancellationSignal for NoCancellationSignal {
    fn cancellation_id(&self) -> Option<&str> {
        None
    }

    fn is_cancelled(&self) -> bool {
        false
    }
}

pub struct CtrlCSignal {
    cancellation_id: &'static str,
    cancelled: Arc<AtomicBool>,
}

impl CtrlCSignal {
    pub fn install() -> Result<Self, CliError> {
        let cancelled = Arc::new(AtomicBool::new(false));
        let handler_cancelled = Arc::clone(&cancelled);
        ctrlc::set_handler(move || {
            handler_cancelled.store(true, Ordering::SeqCst);
        })
        .map_err(|error| CliError::internal(format!("install Ctrl+C handler failed: {error}")))?;

        Ok(Self {
            cancellation_id: DEFAULT_CLI_CANCELLATION_ID,
            cancelled,
        })
    }
}

impl CliCancellationSignal for CtrlCSignal {
    fn cancellation_id(&self) -> Option<&str> {
        Some(self.cancellation_id)
    }

    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}

pub struct RealIpcClient {
    pipe_name: NamedPipeName,
}

impl RealIpcClient {
    #[must_use]
    pub fn with_pipe_name(pipe_name: NamedPipeName) -> Self {
        Self { pipe_name }
    }

    pub fn default_local_service() -> Result<Self, CliError> {
        let pipe_name = NamedPipeName::new(DEFAULT_SERVICE_PIPE_SEGMENT).map_err(|error| {
            CliError::internal(format!("invalid default service pipe name: {error:?}"))
        })?;
        Ok(Self { pipe_name })
    }
}

impl CliIpcClient for RealIpcClient {
    fn send(&mut self, request: IpcRequest) -> Result<IpcResponse, CliServiceError> {
        NamedPipeTransport::send_request(
            &self.pipe_name,
            ClientIdentity::local_user("CLI"),
            request,
        )
        .map_err(map_transport_error)
    }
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
            exit_code: EXIT_USAGE,
            message: message.into(),
        }
    }

    #[must_use]
    pub fn scan_failed(message: impl Into<String>) -> Self {
        Self {
            exit_code: EXIT_INTERNAL_ERROR,
            message: message.into(),
        }
    }

    #[must_use]
    pub fn internal(message: impl Into<String>) -> Self {
        Self {
            exit_code: EXIT_INTERNAL_ERROR,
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
        Some("status") => {
            let output = parse_output_flags(&args[2..], false)?;
            Ok(CliCommand::Status { output })
        }
        Some("volumes") => {
            let output = parse_output_flags(&args[2..], false)?;
            Ok(CliCommand::Volumes { output })
        }
        Some("folders") => parse_folders_args(&args[2..]),
        Some("search") => parse_search_args(&args[2..]),
        Some("rebuild") => parse_rebuild_args(&args[2..]),
        Some("diagnostics") => parse_diagnostics_args(&args[2..]),
        Some("alpha-triage") => parse_alpha_triage_args(&args[2..]),
        Some("v1-regression") => parse_v1_regression_args(&args[2..]),
        Some("profile") => parse_profile_args(&args[2..]),
        Some("file-list") => parse_file_list_args(&args[2..]),
        _ => Err(CliError::usage(scan_usage())),
    }
}

fn parse_output_flags(args: &[String], allow_paths: bool) -> Result<OutputMode, CliError> {
    let mut output = OutputMode::Human;
    let mut index = 0_usize;
    while index < args.len() {
        match args[index].as_str() {
            "--output" => {
                let value = args
                    .get(index + 1)
                    .ok_or_else(|| CliError::usage(general_usage()))?;
                output = parse_output_mode(value, allow_paths)?;
                index += 2;
            }
            "--json" => {
                output = OutputMode::Json;
                index += 1;
            }
            _ => return Err(CliError::usage(general_usage())),
        }
    }
    Ok(output)
}

fn parse_search_args(args: &[String]) -> Result<CliCommand, CliError> {
    let mut query_parts = Vec::new();
    let mut output = OutputMode::Human;
    let mut limit = DEFAULT_SEARCH_LIMIT;
    let mut offset = 0_usize;
    let mut timeout_ms = None;
    let mut index = 0_usize;

    while index < args.len() {
        match args[index].as_str() {
            "--output" => {
                let value = args
                    .get(index + 1)
                    .ok_or_else(|| CliError::usage(search_usage()))?;
                output = parse_output_mode(value, true)?;
                index += 2;
            }
            "--json" => {
                output = OutputMode::Json;
                index += 1;
            }
            "--limit" => {
                limit = parse_usize_flag(args.get(index + 1), search_usage())?;
                index += 2;
            }
            "--offset" => {
                offset = parse_usize_flag(args.get(index + 1), search_usage())?;
                index += 2;
            }
            "--timeout-ms" => {
                timeout_ms = Some(parse_u64_flag(args.get(index + 1), search_usage())?);
                index += 2;
            }
            value if value.starts_with('-') => return Err(CliError::usage(search_usage())),
            value => {
                query_parts.push(value.to_owned());
                index += 1;
            }
        }
    }

    if query_parts.is_empty() {
        return Err(CliError::usage(search_usage()));
    }

    Ok(CliCommand::Search {
        query: query_parts.join(" "),
        output,
        limit,
        offset,
        timeout_ms,
    })
}

fn parse_folders_args(args: &[String]) -> Result<CliCommand, CliError> {
    match args.first().map(String::as_str) {
        Some("add") => {
            let (id, rest) = take_required_arg(&args[1..], folders_usage())?;
            let (path, rest) = take_required_arg(rest, folders_usage())?;
            let output = parse_output_flags(rest, false)?;
            Ok(CliCommand::FolderAdd {
                id: id.to_owned(),
                path: path.to_owned(),
                output,
            })
        }
        Some("remove") => {
            let (id, rest) = take_required_arg(&args[1..], folders_usage())?;
            let output = parse_output_flags(rest, false)?;
            Ok(CliCommand::FolderRemove {
                id: id.to_owned(),
                output,
            })
        }
        Some("rebuild") => parse_folder_rebuild_args(&args[1..]),
        _ => {
            let output = parse_output_flags(args, false)?;
            Ok(CliCommand::Folders { output })
        }
    }
}

fn parse_folder_rebuild_args(args: &[String]) -> Result<CliCommand, CliError> {
    let (id, rest) = take_required_arg(args, folders_usage())?;
    let mut force = false;
    let mut output = OutputMode::Human;
    let mut index = 0_usize;
    while index < rest.len() {
        match rest[index].as_str() {
            "--force" => {
                force = true;
                index += 1;
            }
            "--output" => {
                let value = rest
                    .get(index + 1)
                    .ok_or_else(|| CliError::usage(folders_usage()))?;
                output = parse_output_mode(value, false)?;
                index += 2;
            }
            "--json" => {
                output = OutputMode::Json;
                index += 1;
            }
            _ => return Err(CliError::usage(folders_usage())),
        }
    }
    if !force {
        return Err(CliError::usage(
            "folders rebuild requires --force; usage: ffinder folders rebuild <id> --force",
        ));
    }
    Ok(CliCommand::FolderRebuild {
        id: id.to_owned(),
        force,
        output,
    })
}

fn parse_rebuild_args(args: &[String]) -> Result<CliCommand, CliError> {
    let mut target = None;
    let mut force = false;
    let mut output = OutputMode::Human;
    let mut index = 0_usize;

    while index < args.len() {
        match args[index].as_str() {
            "--force" => {
                force = true;
                index += 1;
            }
            "--output" => {
                let value = args
                    .get(index + 1)
                    .ok_or_else(|| CliError::usage(rebuild_usage()))?;
                output = parse_output_mode(value, false)?;
                index += 2;
            }
            "--json" => {
                output = OutputMode::Json;
                index += 1;
            }
            value if value.starts_with('-') => return Err(CliError::usage(rebuild_usage())),
            value => {
                if target.replace(value.to_owned()).is_some() {
                    return Err(CliError::usage(rebuild_usage()));
                }
                index += 1;
            }
        }
    }

    let target = target.ok_or_else(|| CliError::usage(rebuild_usage()))?;
    if !force {
        return Err(CliError::usage(
            "rebuild requires --force; usage: ffinder rebuild <target> --force",
        ));
    }

    Ok(CliCommand::Rebuild {
        target,
        force,
        output,
    })
}

fn parse_diagnostics_args(args: &[String]) -> Result<CliCommand, CliError> {
    match args.first().map(String::as_str) {
        Some("collect") => {
            let output = parse_output_flags(&args[1..], false)?;
            Ok(CliCommand::DiagnosticsCollect { output })
        }
        Some("repair-plan") => {
            let output = parse_output_flags(&args[1..], false)?;
            Ok(CliCommand::DiagnosticsRepairPlan { output })
        }
        Some("bundle") => {
            let (output_dir, rest) = take_required_arg(&args[1..], diagnostics_usage())?;
            let mut include_logs = Vec::new();
            let mut output = OutputMode::Human;
            let mut index = 0_usize;
            while index < rest.len() {
                match rest[index].as_str() {
                    "--include-log" => {
                        let value = rest
                            .get(index + 1)
                            .ok_or_else(|| CliError::usage(diagnostics_usage()))?;
                        include_logs.push(value.to_owned());
                        index += 2;
                    }
                    "--output" => {
                        let value = rest
                            .get(index + 1)
                            .ok_or_else(|| CliError::usage(diagnostics_usage()))?;
                        output = parse_output_mode(value, false)?;
                        index += 2;
                    }
                    "--json" => {
                        output = OutputMode::Json;
                        index += 1;
                    }
                    _ => return Err(CliError::usage(diagnostics_usage())),
                }
            }
            Ok(CliCommand::DiagnosticsBundle {
                output_dir: output_dir.to_owned(),
                include_logs,
                output,
            })
        }
        _ => Err(CliError::usage(diagnostics_usage())),
    }
}

fn parse_alpha_triage_args(args: &[String]) -> Result<CliCommand, CliError> {
    match args.first().map(String::as_str) {
        Some("summarize") => {
            let mut issues = Vec::new();
            let mut output = OutputMode::Human;
            let mut index = 1_usize;
            while index < args.len() {
                match args[index].as_str() {
                    "--issue" => {
                        let id = args
                            .get(index + 1)
                            .ok_or_else(|| CliError::usage(alpha_triage_usage()))?;
                        let category = args
                            .get(index + 2)
                            .ok_or_else(|| CliError::usage(alpha_triage_usage()))
                            .and_then(|value| {
                                AlphaIssueCategory::parse(value).map_err(CliError::usage)
                            })?;
                        let severity = args
                            .get(index + 3)
                            .ok_or_else(|| CliError::usage(alpha_triage_usage()))
                            .and_then(|value| {
                                AlphaIssueSeverity::parse(value).map_err(CliError::usage)
                            })?;
                        let title = args
                            .get(index + 4)
                            .ok_or_else(|| CliError::usage(alpha_triage_usage()))?;
                        let issue = AlphaIssue::new(id, category, severity, title)
                            .map_err(CliError::usage)?;
                        issues.push(issue);
                        index += 5;
                    }
                    "--output" => {
                        let value = args
                            .get(index + 1)
                            .ok_or_else(|| CliError::usage(alpha_triage_usage()))?;
                        output = parse_output_mode(value, false)?;
                        index += 2;
                    }
                    "--json" => {
                        output = OutputMode::Json;
                        index += 1;
                    }
                    _ => return Err(CliError::usage(alpha_triage_usage())),
                }
            }

            if issues.is_empty() {
                return Err(CliError::usage(alpha_triage_usage()));
            }

            Ok(CliCommand::AlphaTriageSummarize { issues, output })
        }
        _ => Err(CliError::usage(alpha_triage_usage())),
    }
}

fn parse_v1_regression_args(args: &[String]) -> Result<CliCommand, CliError> {
    match args.first().map(String::as_str) {
        Some("check") => {
            let output = parse_output_flags(&args[1..], false)?;
            Ok(CliCommand::V1RegressionCheck { output })
        }
        _ => Err(CliError::usage(v1_regression_usage())),
    }
}

fn parse_profile_args(args: &[String]) -> Result<CliCommand, CliError> {
    match args.first().map(String::as_str) {
        Some("default-path") => {
            let mut local_app_data = None;
            let mut output = OutputMode::Human;
            let mut index = 1_usize;
            while index < args.len() {
                match args[index].as_str() {
                    "--local-app-data" => {
                        let value = args
                            .get(index + 1)
                            .ok_or_else(|| CliError::usage(profile_usage()))?;
                        local_app_data = Some(value.to_owned());
                        index += 2;
                    }
                    "--output" => {
                        let value = args
                            .get(index + 1)
                            .ok_or_else(|| CliError::usage(profile_usage()))?;
                        output = parse_output_mode(value, false)?;
                        index += 2;
                    }
                    "--json" => {
                        output = OutputMode::Json;
                        index += 1;
                    }
                    _ => return Err(CliError::usage(profile_usage())),
                }
            }
            Ok(CliCommand::ProfileDefaultPath {
                local_app_data,
                output,
            })
        }
        Some("show") => {
            let (profile_path, rest) = take_required_arg(&args[1..], profile_usage())?;
            let output = parse_output_flags(rest, false)?;
            Ok(CliCommand::ProfileShow {
                profile_path: profile_path.to_owned(),
                output,
            })
        }
        Some("record-search") => {
            let (profile_path, rest) = take_required_arg(&args[1..], profile_usage())?;
            let mut query_parts = Vec::new();
            let mut output = OutputMode::Human;
            let mut history_limit = DEFAULT_PROFILE_HISTORY_LIMIT;
            let mut index = 0_usize;
            while index < rest.len() {
                match rest[index].as_str() {
                    "--history-limit" => {
                        history_limit = parse_usize_flag(rest.get(index + 1), profile_usage())?;
                        index += 2;
                    }
                    "--output" => {
                        let value = rest
                            .get(index + 1)
                            .ok_or_else(|| CliError::usage(profile_usage()))?;
                        output = parse_output_mode(value, false)?;
                        index += 2;
                    }
                    "--json" => {
                        output = OutputMode::Json;
                        index += 1;
                    }
                    value if value.starts_with('-') => {
                        return Err(CliError::usage(profile_usage()));
                    }
                    value => {
                        query_parts.push(value.to_owned());
                        index += 1;
                    }
                }
            }
            if query_parts.is_empty() {
                return Err(CliError::usage(profile_usage()));
            }
            Ok(CliCommand::ProfileRecordSearch {
                profile_path: profile_path.to_owned(),
                query: query_parts.join(" "),
                history_limit,
                output,
            })
        }
        Some("add-filter") => {
            let (profile_path, rest) = take_required_arg(&args[1..], profile_usage())?;
            let (name, rest) = take_required_arg(rest, profile_usage())?;
            let (query, rest) = take_required_arg(rest, profile_usage())?;
            let output = parse_output_flags(rest, false)?;
            Ok(CliCommand::ProfileAddFilter {
                profile_path: profile_path.to_owned(),
                name: name.to_owned(),
                query: query.to_owned(),
                output,
            })
        }
        Some("add-bookmark") => {
            let (profile_path, rest) = take_required_arg(&args[1..], profile_usage())?;
            let (name, rest) = take_required_arg(rest, profile_usage())?;
            let (path, rest) = take_required_arg(rest, profile_usage())?;
            let output = parse_output_flags(rest, false)?;
            Ok(CliCommand::ProfileAddBookmark {
                profile_path: profile_path.to_owned(),
                name: name.to_owned(),
                path: path.to_owned(),
                output,
            })
        }
        _ => Err(CliError::usage(profile_usage())),
    }
}

fn parse_file_list_args(args: &[String]) -> Result<CliCommand, CliError> {
    match args.first().map(String::as_str) {
        Some("export") => {
            let (output_path, rest) = take_required_arg(&args[1..], file_list_usage())?;
            let mut output = OutputMode::Human;
            let mut source = "manual".to_owned();
            let mut paths = Vec::new();
            let mut index = 0_usize;
            while index < rest.len() {
                match rest[index].as_str() {
                    "--source" => {
                        source = rest
                            .get(index + 1)
                            .ok_or_else(|| CliError::usage(file_list_usage()))?
                            .to_owned();
                        index += 2;
                    }
                    "--output" => {
                        let value = rest
                            .get(index + 1)
                            .ok_or_else(|| CliError::usage(file_list_usage()))?;
                        output = parse_output_mode(value, false)?;
                        index += 2;
                    }
                    "--json" => {
                        output = OutputMode::Json;
                        index += 1;
                    }
                    value if value.starts_with('-') => {
                        return Err(CliError::usage(file_list_usage()));
                    }
                    value => {
                        paths.push(value.to_owned());
                        index += 1;
                    }
                }
            }
            if paths.is_empty() {
                return Err(CliError::usage(file_list_usage()));
            }
            Ok(CliCommand::FileListExport {
                output_path: output_path.to_owned(),
                paths,
                source,
                output,
            })
        }
        Some("import") => {
            let (input_path, rest) = take_required_arg(&args[1..], file_list_usage())?;
            let output = parse_output_flags(rest, false)?;
            Ok(CliCommand::FileListImport {
                input_path: input_path.to_owned(),
                output,
            })
        }
        _ => Err(CliError::usage(file_list_usage())),
    }
}

fn take_required_arg<'a>(
    args: &'a [String],
    usage: &'static str,
) -> Result<(&'a str, &'a [String]), CliError> {
    let value = args.first().ok_or_else(|| CliError::usage(usage))?;
    if value.starts_with('-') {
        return Err(CliError::usage(usage));
    }
    Ok((value, &args[1..]))
}

fn parse_output_mode(value: &str, allow_paths: bool) -> Result<OutputMode, CliError> {
    match value {
        "human" => Ok(OutputMode::Human),
        "json" => Ok(OutputMode::Json),
        "csv" => Ok(OutputMode::Csv),
        "paths" if allow_paths => Ok(OutputMode::Paths),
        _ => Err(CliError::usage("unsupported output mode")),
    }
}

fn parse_usize_flag(value: Option<&String>, usage: &str) -> Result<usize, CliError> {
    value
        .ok_or_else(|| CliError::usage(usage))?
        .parse()
        .map_err(|_| CliError::usage(usage))
}

fn parse_u64_flag(value: Option<&String>, usage: &str) -> Result<u64, CliError> {
    value
        .ok_or_else(|| CliError::usage(usage))?
        .parse()
        .map_err(|_| CliError::usage(usage))
}

fn negotiate<C: CliIpcClient>(client: &mut C, output: OutputMode) -> Result<(), CliOutcome> {
    match client.send(IpcRequest::Negotiate {
        client_min_version: CURRENT_PROTOCOL_VERSION,
        client_max_version: CURRENT_PROTOCOL_VERSION,
    }) {
        Ok(IpcResponse::Negotiated { version }) if version == CURRENT_PROTOCOL_VERSION => Ok(()),
        Ok(IpcResponse::Negotiated { version }) => Err(CliOutcome {
            exit_code: EXIT_INTERNAL_ERROR,
            stdout: String::new(),
            stderr: render_error(
                output,
                "unsupported_version",
                &format!("service negotiated unsupported protocol version {version}"),
            ),
        }),
        Ok(response) => Err(ipc_response_outcome(response, output)),
        Err(error) => Err(service_error_outcome(error, output)),
    }
}

fn run_status<C: CliIpcClient>(client: &mut C, output: OutputMode) -> CliOutcome {
    if let Err(outcome) = negotiate(client, output) {
        return outcome;
    }

    match client.send(IpcRequest::Status) {
        Ok(IpcResponse::Status(status)) => CliOutcome {
            exit_code: EXIT_SUCCESS,
            stdout: render_status(&status, output),
            stderr: String::new(),
        },
        Ok(response) => ipc_response_outcome(response, output),
        Err(error) => service_error_outcome(error, output),
    }
}

fn run_volumes<C: CliIpcClient>(client: &mut C, output: OutputMode) -> CliOutcome {
    if let Err(outcome) = negotiate(client, output) {
        return outcome;
    }

    match client.send(IpcRequest::Status) {
        Ok(IpcResponse::Status(status)) => CliOutcome {
            exit_code: EXIT_SUCCESS,
            stdout: render_volumes(&status.volume_statuses, output),
            stderr: String::new(),
        },
        Ok(response) => ipc_response_outcome(response, output),
        Err(error) => service_error_outcome(error, output),
    }
}

fn run_folders<C: CliIpcClient>(client: &mut C, output: OutputMode) -> CliOutcome {
    if let Err(outcome) = negotiate(client, output) {
        return outcome;
    }

    match client.send(IpcRequest::FolderRoots) {
        Ok(IpcResponse::FolderRoots { roots }) => CliOutcome {
            exit_code: EXIT_SUCCESS,
            stdout: render_folders(&roots, output),
            stderr: String::new(),
        },
        Ok(response) => ipc_response_outcome(response, output),
        Err(error) => service_error_outcome(error, output),
    }
}

fn run_folder_add<C: CliIpcClient>(
    client: &mut C,
    id: &str,
    path: &str,
    output: OutputMode,
) -> CliOutcome {
    if let Err(outcome) = negotiate(client, output) {
        return outcome;
    }

    match client.send(IpcRequest::FolderRootAdd {
        id: id.to_owned(),
        path: path.to_owned(),
    }) {
        Ok(IpcResponse::FolderRootChanged { root }) => CliOutcome {
            exit_code: EXIT_SUCCESS,
            stdout: render_folder_changed("folders add", &root, output),
            stderr: String::new(),
        },
        Ok(response) => ipc_response_outcome(response, output),
        Err(error) => service_error_outcome(error, output),
    }
}

fn run_folder_remove<C: CliIpcClient>(client: &mut C, id: &str, output: OutputMode) -> CliOutcome {
    if let Err(outcome) = negotiate(client, output) {
        return outcome;
    }

    match client.send(IpcRequest::FolderRootRemove { id: id.to_owned() }) {
        Ok(IpcResponse::FolderRootRemoved { id }) => CliOutcome {
            exit_code: EXIT_SUCCESS,
            stdout: render_folder_removed(&id, output),
            stderr: String::new(),
        },
        Ok(response) => ipc_response_outcome(response, output),
        Err(error) => service_error_outcome(error, output),
    }
}

fn run_folder_rebuild<C: CliIpcClient>(
    client: &mut C,
    id: &str,
    force: bool,
    output: OutputMode,
) -> CliOutcome {
    if let Err(outcome) = negotiate(client, output) {
        return outcome;
    }

    match client.send(IpcRequest::FolderRootRebuild {
        id: id.to_owned(),
        force,
    }) {
        Ok(IpcResponse::FolderRootRebuilt {
            root,
            generation,
            indexed_entries,
        }) => CliOutcome {
            exit_code: EXIT_SUCCESS,
            stdout: render_folder_rebuilt(&root, generation, indexed_entries, output),
            stderr: String::new(),
        },
        Ok(response) => ipc_response_outcome(response, output),
        Err(error) => service_error_outcome(error, output),
    }
}

fn run_diagnostics_collect<C: CliIpcClient>(client: &mut C, output: OutputMode) -> CliOutcome {
    if let Err(outcome) = negotiate(client, output) {
        return outcome;
    }

    let (status, folder_roots, timeline) = match collect_diagnostics_state(client, output) {
        Ok(state) => state,
        Err(outcome) => return outcome,
    };

    CliOutcome {
        exit_code: EXIT_SUCCESS,
        stdout: render_diagnostics_collect(&status, &folder_roots, &timeline, output),
        stderr: String::new(),
    }
}

fn run_diagnostics_repair_plan<C: CliIpcClient>(client: &mut C, output: OutputMode) -> CliOutcome {
    if let Err(outcome) = negotiate(client, output) {
        return outcome;
    }

    let (status, folder_roots) = match collect_diagnostics_base_state(client, output) {
        Ok(state) => state,
        Err(outcome) => return outcome,
    };

    let _ = collect_diagnostics_timeline(client, output);

    let actions = repair_actions_for_state(&status, &folder_roots);
    CliOutcome {
        exit_code: EXIT_SUCCESS,
        stdout: render_diagnostics_repair_plan(&actions, output),
        stderr: String::new(),
    }
}

fn run_diagnostics_bundle<C: CliIpcClient>(
    client: &mut C,
    output_dir: &str,
    include_logs: &[String],
    output: OutputMode,
) -> CliOutcome {
    if let Err(outcome) = negotiate(client, output) {
        return outcome;
    }

    let (status, folder_roots, timeline) = match collect_diagnostics_state(client, output) {
        Ok(state) => state,
        Err(outcome) => return outcome,
    };

    match write_diagnostics_bundle(output_dir, &status, &folder_roots, &timeline, include_logs) {
        Ok(files) => CliOutcome {
            exit_code: EXIT_SUCCESS,
            stdout: render_diagnostics_bundle(output_dir, files, output),
            stderr: String::new(),
        },
        Err(error) => error_outcome(error),
    }
}

fn collect_diagnostics_state<C: CliIpcClient>(
    client: &mut C,
    output: OutputMode,
) -> Result<(StatusResponse, Vec<FolderRootStatus>, HealthTimeline), CliOutcome> {
    let (status, folder_roots) = collect_diagnostics_base_state(client, output)?;
    let timeline = collect_diagnostics_timeline(client, output)?;

    Ok((status, folder_roots, timeline))
}

fn collect_diagnostics_base_state<C: CliIpcClient>(
    client: &mut C,
    output: OutputMode,
) -> Result<(StatusResponse, Vec<FolderRootStatus>), CliOutcome> {
    let status = match client.send(IpcRequest::Status) {
        Ok(IpcResponse::Status(status)) => status,
        Ok(response) => return Err(ipc_response_outcome(response, output)),
        Err(error) => return Err(service_error_outcome(error, output)),
    };

    let folder_roots = match client.send(IpcRequest::FolderRoots) {
        Ok(IpcResponse::FolderRoots { roots }) => roots,
        Ok(response) => return Err(ipc_response_outcome(response, output)),
        Err(error) => return Err(service_error_outcome(error, output)),
    };

    Ok((status, folder_roots))
}

fn collect_diagnostics_timeline<C: CliIpcClient>(
    client: &mut C,
    output: OutputMode,
) -> Result<HealthTimeline, CliOutcome> {
    match client.send(IpcRequest::DiagnosticsTimeline) {
        Ok(IpcResponse::DiagnosticsTimeline { timeline }) => Ok(timeline),
        Ok(response) => Err(ipc_response_outcome(response, output)),
        Err(error) => Err(service_error_outcome(error, output)),
    }
}

fn run_search<C: CliIpcClient>(
    client: &mut C,
    query: &str,
    output: OutputMode,
    limit: usize,
    offset: usize,
    timeout_ms: Option<u64>,
    cancellation_signal: &impl CliCancellationSignal,
) -> CliOutcome {
    if let Err(outcome) = negotiate(client, output) {
        return outcome;
    }

    let cancellation_id = timeout_ms
        .map(|_| DEFAULT_CLI_CANCELLATION_ID.to_owned())
        .or_else(|| cancellation_signal.cancellation_id().map(str::to_owned));
    if cancellation_signal.is_cancelled() {
        if let Some(cancellation_id) = cancellation_id {
            let _ = client.send(IpcRequest::Cancel(CancelRequest { cancellation_id }));
        }
        return CliOutcome {
            exit_code: EXIT_CANCELLED,
            stdout: String::new(),
            stderr: render_error(output, "cancelled", "search cancelled by Ctrl+C"),
        };
    }

    let request = IpcRequest::Search(SearchRequest {
        query: query.to_owned(),
        page: PageSpec { offset, limit },
        cancellation_id: cancellation_id.clone(),
    });

    match client.send(request) {
        Ok(IpcResponse::Search {
            generation,
            rows,
            next_offset,
        }) => {
            if rows.is_empty() {
                return no_results_outcome(output);
            }
            CliOutcome {
                exit_code: EXIT_SUCCESS,
                stdout: render_search(generation, &rows, next_offset, output),
                stderr: String::new(),
            }
        }
        Ok(response) => ipc_response_outcome(response, output),
        Err(CliServiceError::TimedOut { cancellation_id }) => {
            let _ = client.send(IpcRequest::Cancel(CancelRequest { cancellation_id }));
            CliOutcome {
                exit_code: EXIT_CANCELLED,
                stdout: String::new(),
                stderr: render_error(
                    output,
                    "cancelled",
                    "search timed out and cancellation was requested",
                ),
            }
        }
        Err(error) => service_error_outcome(error, output),
    }
}

fn run_rebuild<C: CliIpcClient>(
    client: &mut C,
    target: &str,
    force: bool,
    output: OutputMode,
) -> CliOutcome {
    if let Err(outcome) = negotiate(client, output) {
        return outcome;
    }

    match client.send(IpcRequest::Rebuild(RebuildRequest {
        target: target.to_owned(),
        force,
    })) {
        Ok(IpcResponse::RebuildAccepted { target }) => CliOutcome {
            exit_code: EXIT_SUCCESS,
            stdout: render_rebuild(&target, output),
            stderr: String::new(),
        },
        Ok(response) => ipc_response_outcome(response, output),
        Err(error) => service_error_outcome(error, output),
    }
}

pub fn run_with<I, S, F>(args: I, scan: F) -> CliOutcome
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
    F: FnOnce(&DriveRoot) -> Result<ScanSnapshot, CliError>,
{
    let mut client = match RealIpcClient::default_local_service() {
        Ok(client) => client,
        Err(error) => return error_outcome(error),
    };
    run_with_ipc(args, scan, &mut client)
}

pub fn run_with_ipc<I, S, F, C>(args: I, scan: F, client: &mut C) -> CliOutcome
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
    F: FnOnce(&DriveRoot) -> Result<ScanSnapshot, CliError>,
    C: CliIpcClient,
{
    run_with_ipc_and_cancellation(args, scan, client, &NoCancellationSignal)
}

pub fn run_with_ipc_and_cancellation<I, S, F, C, N>(
    args: I,
    scan: F,
    client: &mut C,
    cancellation_signal: &N,
) -> CliOutcome
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
    F: FnOnce(&DriveRoot) -> Result<ScanSnapshot, CliError>,
    C: CliIpcClient,
    N: CliCancellationSignal,
{
    match parse_args(args) {
        Ok(CliCommand::Scan { root }) => match scan(&root) {
            Ok(snapshot) => CliOutcome {
                exit_code: EXIT_SUCCESS,
                stdout: render_scan_report(&root, &snapshot),
                stderr: String::new(),
            },
            Err(error) => error_outcome(error),
        },
        Ok(CliCommand::Status { output }) => run_status(client, output),
        Ok(CliCommand::Volumes { output }) => run_volumes(client, output),
        Ok(CliCommand::Folders { output }) => run_folders(client, output),
        Ok(CliCommand::FolderAdd { id, path, output }) => {
            run_folder_add(client, &id, &path, output)
        }
        Ok(CliCommand::FolderRemove { id, output }) => run_folder_remove(client, &id, output),
        Ok(CliCommand::FolderRebuild { id, force, output }) => {
            run_folder_rebuild(client, &id, force, output)
        }
        Ok(CliCommand::DiagnosticsCollect { output }) => run_diagnostics_collect(client, output),
        Ok(CliCommand::DiagnosticsRepairPlan { output }) => {
            run_diagnostics_repair_plan(client, output)
        }
        Ok(CliCommand::DiagnosticsBundle {
            output_dir,
            include_logs,
            output,
        }) => run_diagnostics_bundle(client, &output_dir, &include_logs, output),
        Ok(CliCommand::AlphaTriageSummarize { issues, output }) => {
            run_alpha_triage_summarize(issues, output)
        }
        Ok(CliCommand::V1RegressionCheck { output }) => run_v1_regression_check(output),
        Ok(CliCommand::Search {
            query,
            output,
            limit,
            offset,
            timeout_ms,
        }) => run_search(
            client,
            &query,
            output,
            limit,
            offset,
            timeout_ms,
            cancellation_signal,
        ),
        Ok(CliCommand::Rebuild {
            target,
            force,
            output,
        }) => run_rebuild(client, &target, force, output),
        Ok(CliCommand::ProfileShow {
            profile_path,
            output,
        }) => run_profile_show(&profile_path, output),
        Ok(CliCommand::ProfileDefaultPath {
            local_app_data,
            output,
        }) => run_profile_default_path(local_app_data.as_deref(), output),
        Ok(CliCommand::ProfileRecordSearch {
            profile_path,
            query,
            history_limit,
            output,
        }) => run_profile_record_search(&profile_path, &query, history_limit, output),
        Ok(CliCommand::ProfileAddFilter {
            profile_path,
            name,
            query,
            output,
        }) => run_profile_add_filter(&profile_path, &name, &query, output),
        Ok(CliCommand::ProfileAddBookmark {
            profile_path,
            name,
            path,
            output,
        }) => run_profile_add_bookmark(&profile_path, &name, &path, output),
        Ok(CliCommand::FileListExport {
            output_path,
            paths,
            source,
            output,
        }) => run_file_list_export(&output_path, &paths, &source, output),
        Ok(CliCommand::FileListImport { input_path, output }) => {
            run_file_list_import(&input_path, output)
        }
        Err(error) => error_outcome(error),
    }
}

pub fn run(args: impl IntoIterator<Item = String>) -> CliOutcome {
    let mut client = match RealIpcClient::default_local_service() {
        Ok(client) => client,
        Err(error) => return error_outcome(error),
    };
    let cancellation_signal = match CtrlCSignal::install() {
        Ok(signal) => signal,
        Err(error) => return error_outcome(error),
    };
    run_with_ipc_and_cancellation(args, scan_drive_once, &mut client, &cancellation_signal)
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

fn render_status(status: &StatusResponse, output: OutputMode) -> String {
    match output {
        OutputMode::Human => format!(
            concat!(
                "status=ok\n",
                "command=status\n",
                "health={health}\n",
                "generation={generation}\n",
                "volumes={volumes}\n",
                "client_sid={client_sid}\n"
            ),
            health = health_text(status.health),
            generation = optional_generation_text(status.generation),
            volumes = status.volume_statuses.len(),
            client_sid = status.client_sid,
        ),
        OutputMode::Json => {
            let volumes = status
                .volumes
                .iter()
                .map(|volume| json_string(volume))
                .collect::<Vec<_>>()
                .join(",");
            let volume_statuses = status
                .volume_statuses
                .iter()
                .map(json_volume_status)
                .collect::<Vec<_>>()
                .join(",");
            format!(
                concat!(
                    "{{\"status\":\"ok\",\"command\":\"status\",\"health\":\"{health}\",",
                    "\"generation\":{generation},\"volumes\":[{volumes}],",
                    "\"volume_statuses\":[{volume_statuses}],\"client_sid\":{client_sid}}}\n"
                ),
                health = health_text(status.health),
                generation = optional_generation_json(status.generation),
                volumes = volumes,
                volume_statuses = volume_statuses,
                client_sid = json_string(&status.client_sid),
            )
        }
        OutputMode::Csv => {
            let mut output = String::from("field,value\n");
            output.push_str(&format!("health,{}\n", health_text(status.health)));
            output.push_str(&format!(
                "generation,{}\n",
                optional_generation_text(status.generation)
            ));
            output.push_str(&format!("volumes,{}\n", status.volume_statuses.len()));
            output
        }
        OutputMode::Paths => String::new(),
    }
}

fn render_volumes(volumes: &[VolumeStatus], output: OutputMode) -> String {
    match output {
        OutputMode::Human => {
            let mut rendered = format!("status=ok\ncommand=volumes\nvolumes={}\n", volumes.len());
            for volume in volumes {
                rendered.push_str(&format!(
                    "volume={} freshness={} dirty_reason={}\n",
                    volume.root,
                    freshness_text(volume.freshness),
                    volume.dirty_reason.as_deref().unwrap_or("")
                ));
            }
            rendered
        }
        OutputMode::Json => {
            let volume_statuses = volumes
                .iter()
                .map(json_volume_status)
                .collect::<Vec<_>>()
                .join(",");
            format!(
                "{{\"status\":\"ok\",\"command\":\"volumes\",\"volumes\":[{volume_statuses}]}}\n"
            )
        }
        OutputMode::Csv => {
            let mut rendered = String::from("root,freshness,dirty_reason\n");
            for volume in volumes {
                rendered.push_str(&format!(
                    "{},{},{}\n",
                    csv_field(&volume.root),
                    freshness_text(volume.freshness),
                    csv_field(volume.dirty_reason.as_deref().unwrap_or(""))
                ));
            }
            rendered
        }
        OutputMode::Paths => {
            volumes
                .iter()
                .map(|volume| volume.root.as_str())
                .collect::<Vec<_>>()
                .join("\n")
                + "\n"
        }
    }
}

fn render_folders(roots: &[FolderRootStatus], output: OutputMode) -> String {
    match output {
        OutputMode::Human => {
            let mut rendered = format!("status=ok\ncommand=folders\nroots={}\n", roots.len());
            for root in roots {
                rendered.push_str(&format!(
                    "root={} path={} freshness={} detail={}\n",
                    root.id,
                    root.path,
                    folder_freshness_text(root.freshness),
                    root.detail.as_deref().unwrap_or("")
                ));
            }
            rendered
        }
        OutputMode::Json => {
            let roots = roots
                .iter()
                .map(json_folder_root_status)
                .collect::<Vec<_>>()
                .join(",");
            format!("{{\"status\":\"ok\",\"command\":\"folders\",\"roots\":[{roots}]}}\n")
        }
        OutputMode::Csv => {
            let mut rendered = String::from("id,path,freshness,detail\n");
            for root in roots {
                rendered.push_str(&format!(
                    "{},{},{},{}\n",
                    csv_field(&root.id),
                    csv_field(&root.path),
                    folder_freshness_text(root.freshness),
                    csv_field(root.detail.as_deref().unwrap_or(""))
                ));
            }
            rendered
        }
        OutputMode::Paths => {
            roots
                .iter()
                .map(|root| root.path.as_str())
                .collect::<Vec<_>>()
                .join("\n")
                + "\n"
        }
    }
}

fn render_folder_changed(command: &str, root: &FolderRootStatus, output: OutputMode) -> String {
    match output {
        OutputMode::Human => format!(
            concat!(
                "status=ok\n",
                "command={command}\n",
                "id={id}\n",
                "path={path}\n",
                "freshness={freshness}\n",
                "detail={detail}\n"
            ),
            command = command,
            id = root.id,
            path = root.path,
            freshness = folder_freshness_text(root.freshness),
            detail = root.detail.as_deref().unwrap_or(""),
        ),
        OutputMode::Json => format!(
            "{{\"status\":\"ok\",\"command\":{},\"root\":{}}}\n",
            json_string(command),
            json_folder_root_status(root)
        ),
        OutputMode::Csv => format!(
            "id,path,freshness,detail\n{},{},{},{}\n",
            csv_field(&root.id),
            csv_field(&root.path),
            folder_freshness_text(root.freshness),
            csv_field(root.detail.as_deref().unwrap_or(""))
        ),
        OutputMode::Paths => format!("{}\n", root.path),
    }
}

fn render_folder_removed(id: &str, output: OutputMode) -> String {
    match output {
        OutputMode::Human => format!("status=ok\ncommand=folders remove\nid={id}\n"),
        OutputMode::Json => format!(
            "{{\"status\":\"ok\",\"command\":\"folders remove\",\"id\":{}}}\n",
            json_string(id)
        ),
        OutputMode::Csv => format!("id\n{}\n", csv_field(id)),
        OutputMode::Paths => String::new(),
    }
}

fn render_folder_rebuilt(
    root: &FolderRootStatus,
    generation: SnapshotGeneration,
    indexed_entries: usize,
    output: OutputMode,
) -> String {
    match output {
        OutputMode::Human => format!(
            concat!(
                "status=ok\n",
                "command=folders rebuild\n",
                "generation={generation}\n",
                "indexed_entries={indexed_entries}\n",
                "id={id}\n",
                "path={path}\n",
                "freshness={freshness}\n",
                "detail={detail}\n"
            ),
            generation = generation.get(),
            indexed_entries = indexed_entries,
            id = root.id,
            path = root.path,
            freshness = folder_freshness_text(root.freshness),
            detail = root.detail.as_deref().unwrap_or(""),
        ),
        OutputMode::Json => format!(
            "{{\"status\":\"ok\",\"command\":\"folders rebuild\",\"generation\":{},\"indexed_entries\":{},\"root\":{}}}\n",
            generation.get(),
            indexed_entries,
            json_folder_root_status(root)
        ),
        OutputMode::Csv => format!(
            "generation,indexed_entries,id,path,freshness,detail\n{},{},{},{},{},{}\n",
            generation.get(),
            indexed_entries,
            csv_field(&root.id),
            csv_field(&root.path),
            folder_freshness_text(root.freshness),
            csv_field(root.detail.as_deref().unwrap_or(""))
        ),
        OutputMode::Paths => format!("{}\n", root.path),
    }
}

fn render_diagnostics_collect(
    status: &StatusResponse,
    roots: &[FolderRootStatus],
    timeline: &HealthTimeline,
    output: OutputMode,
) -> String {
    match output {
        OutputMode::Human => render_diagnostics_collect_human(status, roots, timeline),
        OutputMode::Json => {
            let volumes = status
                .volume_statuses
                .iter()
                .map(json_volume_status)
                .collect::<Vec<_>>()
                .join(",");
            let folder_roots = roots
                .iter()
                .map(json_folder_root_status)
                .collect::<Vec<_>>()
                .join(",");
            format!(
                concat!(
                    "{{\"status\":\"ok\",\"command\":\"diagnostics collect\",",
                    "\"health\":\"{health}\",\"generation\":{generation},",
                    "\"volumes\":[{volumes}],\"folder_roots\":[{folder_roots}],",
                    "\"client_sid\":{client_sid},\"health_timeline\":{health_timeline}}}\n"
                ),
                health = health_text(status.health),
                generation = optional_generation_json(status.generation),
                volumes = volumes,
                folder_roots = folder_roots,
                client_sid = json_string(&status.client_sid),
                health_timeline = json_health_timeline(timeline),
            )
        }
        OutputMode::Csv => {
            let mut output =
                "kind,name,freshness,detail,timestamp_ms,subject,reason,root_id\n".to_owned();
            for volume in &status.volume_statuses {
                output.push_str(&format!(
                    "volume,{},{},{},,,,\n",
                    csv_field(&volume.root),
                    freshness_text(volume.freshness),
                    csv_field(volume.dirty_reason.as_deref().unwrap_or(""))
                ));
            }
            for root in roots {
                output.push_str(&format!(
                    "folder_root,{},{},{},,,,\n",
                    csv_field(&root.id),
                    folder_freshness_text(root.freshness),
                    csv_field(root.detail.as_deref().unwrap_or(""))
                ));
            }
            for event in timeline.events() {
                let (subject, root_id) = diagnostic_subject_fields(event.subject());
                output.push_str(&format!(
                    "timeline_event,{},{},,{},{},{},{}\n",
                    diagnostic_event_kind_text(event.kind()),
                    "",
                    event.timestamp_ms(),
                    subject,
                    diagnostic_reason_text(event.reason()),
                    root_id.map_or_else(String::new, |root_id| root_id.to_string()),
                ));
            }
            for (root_id, timestamp_ms) in timeline.successful_reconciles() {
                output.push_str(&format!(
                    "successful_reconcile,,,,{timestamp_ms},folder_root,,{}\n",
                    root_id.slot()
                ));
            }
            output
        }
        OutputMode::Paths => String::new(),
    }
}

fn render_diagnostics_collect_human(
    status: &StatusResponse,
    roots: &[FolderRootStatus],
    timeline: &HealthTimeline,
) -> String {
    let mut rendered = format!(
        concat!(
            "status=ok\n",
            "command=diagnostics collect\n",
            "health={health}\n",
            "generation={generation}\n",
            "volumes={volumes}\n",
            "folder_roots={folder_roots}\n",
            "dirty_volumes={dirty_volumes}\n",
            "stale_folder_roots={stale_folder_roots}\n",
            "client_sid={client_sid}\n",
            "health_events={health_events}\n",
            "successful_reconciles={successful_reconciles}\n"
        ),
        health = health_text(status.health),
        generation = optional_generation_text(status.generation),
        volumes = status.volume_statuses.len(),
        folder_roots = roots.len(),
        dirty_volumes = status
            .volume_statuses
            .iter()
            .filter(|volume| volume.dirty_reason.is_some())
            .count(),
        stale_folder_roots = roots
            .iter()
            .filter(|root| root.freshness != FolderRootFreshness::Fresh)
            .count(),
        client_sid = status.client_sid,
        health_events = timeline.events().len(),
        successful_reconciles = timeline.successful_reconciles().len(),
    );
    for event in timeline.events() {
        let (subject, root_id) = diagnostic_subject_fields(event.subject());
        rendered.push_str(&format!(
            "health_event timestamp_ms={} kind={} subject={} root_id={} reason={}\n",
            event.timestamp_ms(),
            diagnostic_event_kind_text(event.kind()),
            subject,
            root_id.map_or_else(String::new, |root_id| root_id.to_string()),
            diagnostic_reason_text(event.reason()),
        ));
    }
    for (root_id, timestamp_ms) in timeline.successful_reconciles() {
        rendered.push_str(&format!(
            "successful_reconcile root_id={} timestamp_ms={timestamp_ms}\n",
            root_id.slot()
        ));
    }
    rendered
}

fn render_diagnostics_bundle(output_dir: &str, files: usize, output: OutputMode) -> String {
    match output {
        OutputMode::Human => {
            format!("status=ok\ncommand=diagnostics bundle\npath={output_dir}\nfiles={files}\n")
        }
        OutputMode::Json => format!(
            "{{\"status\":\"ok\",\"command\":\"diagnostics bundle\",\"path\":{},\"files\":{files}}}\n",
            json_string(output_dir)
        ),
        OutputMode::Csv => format!("path,files\n{},{}\n", csv_field(output_dir), files),
        OutputMode::Paths => String::new(),
    }
}

fn render_search(
    generation: SnapshotGeneration,
    rows: &[SearchResultRow],
    next_offset: Option<usize>,
    output: OutputMode,
) -> String {
    match output {
        OutputMode::Human => {
            let mut rendered = format!(
                concat!(
                    "status=ok\n",
                    "command=search\n",
                    "generation={generation}\n",
                    "results={results}\n",
                    "next_offset={next_offset}\n"
                ),
                generation = generation.get(),
                results = rows.len(),
                next_offset = next_offset
                    .map(|value| value.to_string())
                    .unwrap_or_else(|| "none".to_owned()),
            );
            for row in rows {
                rendered.push_str(&format!(
                    "result={} path={}\n",
                    row.item_id().get(),
                    row.path()
                ));
            }
            rendered
        }
        OutputMode::Json => {
            let results = rows
                .iter()
                .map(|row| {
                    format!(
                        "{{\"item_id\":{},\"path\":{},\"source\":{}}}",
                        row.item_id().get(),
                        json_string(row.path()),
                        json_search_result_source(row.source())
                    )
                })
                .collect::<Vec<_>>()
                .join(",");
            format!(
                concat!(
                    "{{\"status\":\"ok\",\"command\":\"search\",\"generation\":{},",
                    "\"next_offset\":{},\"results\":[{}]}}\n"
                ),
                generation.get(),
                optional_usize_json(next_offset),
                results
            )
        }
        OutputMode::Csv => {
            let mut rendered = String::from("item_id,path,source_kind,source\n");
            for row in rows {
                let (source_kind, source_value) = search_result_source_fields(row.source());
                rendered.push_str(&format!(
                    "{},{},{},{}\n",
                    row.item_id().get(),
                    csv_field(row.path()),
                    source_kind,
                    csv_field(&source_value)
                ));
            }
            rendered
        }
        OutputMode::Paths => {
            rows.iter()
                .map(SearchResultRow::path)
                .collect::<Vec<_>>()
                .join("\n")
                + "\n"
        }
    }
}

fn render_rebuild(target: &str, output: OutputMode) -> String {
    match output {
        OutputMode::Human => {
            format!("status=ok\ncommand=rebuild\ntarget={target}\naccepted=true\n")
        }
        OutputMode::Json => format!(
            "{{\"status\":\"ok\",\"command\":\"rebuild\",\"target\":{},\"accepted\":true}}\n",
            json_string(target)
        ),
        OutputMode::Csv => format!("target,accepted\n{},true\n", csv_field(target)),
        OutputMode::Paths => String::new(),
    }
}

fn run_profile_show(profile_path: &str, output: OutputMode) -> CliOutcome {
    match read_profile_or_default(profile_path, UserProfileSettings::history_disabled()) {
        Ok(profile) => CliOutcome {
            exit_code: EXIT_SUCCESS,
            stdout: render_profile_show(&profile, output),
            stderr: String::new(),
        },
        Err(error) => error_outcome(error),
    }
}

fn run_profile_default_path(local_app_data: Option<&str>, output: OutputMode) -> CliOutcome {
    let local_app_data = match local_app_data {
        Some(value) => value.to_owned(),
        None => match env::var("LOCALAPPDATA") {
            Ok(value) => value,
            Err(_) => {
                return error_outcome(CliError::internal(
                    "LOCALAPPDATA is not set; use --local-app-data <dir>",
                ));
            }
        },
    };

    match default_profile_path(local_app_data) {
        Ok(path) => CliOutcome {
            exit_code: EXIT_SUCCESS,
            stdout: render_profile_default_path(&path.to_string_lossy(), output),
            stderr: String::new(),
        },
        Err(error) => error_outcome(CliError::internal(format!(
            "default profile path failed: {error}"
        ))),
    }
}

fn run_profile_record_search(
    profile_path: &str,
    query: &str,
    history_limit: usize,
    output: OutputMode,
) -> CliOutcome {
    let mut profile = match read_profile_or_default(
        profile_path,
        UserProfileSettings::history_enabled(history_limit),
    ) {
        Ok(profile) if profile.settings().is_history_enabled() => profile,
        Ok(_) => UserProfile::new(UserProfileSettings::history_enabled(history_limit)),
        Err(error) => return error_outcome(error),
    };
    profile.record_search(query);
    write_profile(profile_path, &profile)
        .map(|()| CliOutcome {
            exit_code: EXIT_SUCCESS,
            stdout: render_profile_mutation("profile record-search", &profile, output),
            stderr: String::new(),
        })
        .unwrap_or_else(error_outcome)
}

fn run_profile_add_filter(
    profile_path: &str,
    name: &str,
    query: &str,
    output: OutputMode,
) -> CliOutcome {
    let mut profile =
        match read_profile_or_default(profile_path, UserProfileSettings::history_disabled()) {
            Ok(profile) => profile,
            Err(error) => return error_outcome(error),
        };
    profile.add_saved_filter(SavedFilter::new(name, query));
    write_profile(profile_path, &profile)
        .map(|()| CliOutcome {
            exit_code: EXIT_SUCCESS,
            stdout: render_profile_mutation("profile add-filter", &profile, output),
            stderr: String::new(),
        })
        .unwrap_or_else(error_outcome)
}

fn run_profile_add_bookmark(
    profile_path: &str,
    name: &str,
    path: &str,
    output: OutputMode,
) -> CliOutcome {
    let mut profile =
        match read_profile_or_default(profile_path, UserProfileSettings::history_disabled()) {
            Ok(profile) => profile,
            Err(error) => return error_outcome(error),
        };
    profile.add_bookmark(Bookmark::new(name, path));
    write_profile(profile_path, &profile)
        .map(|()| CliOutcome {
            exit_code: EXIT_SUCCESS,
            stdout: render_profile_mutation("profile add-bookmark", &profile, output),
            stderr: String::new(),
        })
        .unwrap_or_else(error_outcome)
}

fn run_file_list_export(
    output_path: &str,
    paths: &[String],
    source: &str,
    output: OutputMode,
) -> CliOutcome {
    let mut export = FileListExport::new();
    for path in paths {
        export = export.with_entry(FileListEntry::new(path, source));
    }

    write_text_file(output_path, &export.to_project_text())
        .map(|()| CliOutcome {
            exit_code: EXIT_SUCCESS,
            stdout: render_file_list_summary("file-list export", export.entries().len(), output),
            stderr: String::new(),
        })
        .unwrap_or_else(error_outcome)
}

fn run_file_list_import(input_path: &str, output: OutputMode) -> CliOutcome {
    let input = match fs::read_to_string(input_path) {
        Ok(input) => input,
        Err(error) => {
            return error_outcome(CliError::internal(format!(
                "read file list failed: {error}"
            )));
        }
    };
    match FileListExport::from_project_text(&input) {
        Ok(export) => CliOutcome {
            exit_code: EXIT_SUCCESS,
            stdout: render_file_list_summary("file-list import", export.entries().len(), output),
            stderr: String::new(),
        },
        Err(error) => error_outcome(CliError::internal(format!(
            "decode file list failed: {error}"
        ))),
    }
}

fn read_profile_or_default(
    profile_path: &str,
    default_settings: UserProfileSettings,
) -> Result<UserProfile, CliError> {
    match fs::read_to_string(profile_path) {
        Ok(input) => UserProfile::from_project_text(&input)
            .map_err(|error| CliError::internal(format!("decode profile failed: {error}"))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Ok(UserProfile::new(default_settings))
        }
        Err(error) => Err(CliError::internal(format!("read profile failed: {error}"))),
    }
}

fn write_profile(profile_path: &str, profile: &UserProfile) -> Result<(), CliError> {
    write_text_file(profile_path, &profile.to_project_text())
}

fn write_text_file(path: &str, contents: &str) -> Result<(), CliError> {
    if let Some(parent) = Path::new(path).parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|error| {
                CliError::internal(format!("create parent directory failed: {error}"))
            })?;
        }
    }
    fs::write(path, contents)
        .map_err(|error| CliError::internal(format!("write file failed: {error}")))
}

fn write_diagnostics_bundle(
    output_dir: &str,
    status: &StatusResponse,
    roots: &[FolderRootStatus],
    timeline: &HealthTimeline,
    include_logs: &[String],
) -> Result<usize, CliError> {
    let output_dir = Path::new(output_dir);
    fs::create_dir_all(output_dir).map_err(|error| {
        CliError::internal(format!("create diagnostics bundle failed: {error}"))
    })?;

    let manifest_path = output_dir.join("FFINDER-DIAGNOSTICS.txt");
    let service_state_path = output_dir.join("service-state.json");
    fs::write(
        service_state_path,
        render_diagnostics_collect(status, roots, timeline, OutputMode::Json),
    )
    .map_err(|error| {
        CliError::internal(format!("write diagnostics service state failed: {error}"))
    })?;

    let health_timeline_path = output_dir.join("health-timeline.json");
    fs::write(health_timeline_path, render_health_timeline(timeline)).map_err(|error| {
        CliError::internal(format!("write diagnostics health timeline failed: {error}"))
    })?;

    let copied_logs = copy_diagnostic_logs(output_dir, include_logs)?;
    fs::write(manifest_path, diagnostics_bundle_manifest(&copied_logs)).map_err(|error| {
        CliError::internal(format!("write diagnostics manifest failed: {error}"))
    })?;

    Ok(3 + copied_logs.len())
}

fn copy_diagnostic_logs(
    output_dir: &Path,
    include_logs: &[String],
) -> Result<Vec<String>, CliError> {
    if include_logs.is_empty() {
        return Ok(Vec::new());
    }

    let logs_dir = output_dir.join("logs");
    fs::create_dir_all(&logs_dir).map_err(|error| {
        CliError::internal(format!("create diagnostics logs dir failed: {error}"))
    })?;

    let mut copied = Vec::new();
    for log_path in include_logs {
        let source = Path::new(log_path);
        let metadata = fs::metadata(source).map_err(|error| {
            CliError::internal(format!("read diagnostics log metadata failed: {error}"))
        })?;
        if !metadata.is_file() {
            return Err(CliError::internal("diagnostics log path is not a file"));
        }
        if metadata.len() > MAX_DIAGNOSTIC_LOG_BYTES {
            return Err(CliError::internal(format!(
                "diagnostics log exceeds {MAX_DIAGNOSTIC_LOG_BYTES} byte limit"
            )));
        }

        let file_name = diagnostic_log_file_name(source, copied.len());
        let destination = logs_dir.join(&file_name);
        fs::copy(source, &destination)
            .map_err(|error| CliError::internal(format!("copy diagnostics log failed: {error}")))?;
        copied.push(format!("logs/{file_name}"));
    }

    Ok(copied)
}

fn diagnostic_log_file_name(source: &Path, index: usize) -> String {
    let raw_name = source
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| format!("log-{index}.txt"));
    let sanitized = raw_name
        .chars()
        .map(|ch| match ch {
            'A'..='Z' | 'a'..='z' | '0'..='9' | '.' | '_' | '-' => ch,
            _ => '_',
        })
        .collect::<String>();
    if sanitized.is_empty() {
        format!("log-{index}.txt")
    } else {
        sanitized
    }
}

fn diagnostics_bundle_manifest(log_files: &[String]) -> String {
    let mut manifest = concat!(
        "FFINDER-DIAGNOSTICS\t1\n",
        "includes_search_results\tfalse\n",
    )
    .to_owned();
    manifest.push_str(&format!(
        "includes_logs\t{}\n",
        if log_files.is_empty() {
            "false"
        } else {
            "true"
        }
    ));
    manifest.push_str(concat!(
        "includes_profile\tfalse\n",
        "telemetry\tnone\n",
        "service_state\tservice-state.json\n",
        "health_timeline\thealth-timeline.json\n",
    ));
    for log_file in log_files {
        manifest.push_str(&format!("log_file\t{log_file}\n"));
    }
    manifest
}

fn render_health_timeline(timeline: &HealthTimeline) -> String {
    format!("{}\n", json_health_timeline(timeline))
}

fn json_health_timeline(timeline: &HealthTimeline) -> String {
    let events = timeline
        .events()
        .iter()
        .map(|event| {
            format!(
                "{{\"timestamp_ms\":{},\"kind\":{},\"subject\":{},\"reason\":{}}}",
                event.timestamp_ms(),
                json_string(diagnostic_event_kind_text(event.kind())),
                json_diagnostic_subject(event.subject()),
                json_string(diagnostic_reason_text(event.reason())),
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let successful_reconciles = timeline
        .successful_reconciles()
        .iter()
        .map(|(root_id, timestamp_ms)| {
            format!(
                "{{\"root_id\":{},\"timestamp_ms\":{timestamp_ms}}}",
                root_id.slot()
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!("{{\"events\":[{events}],\"successful_reconciles\":[{successful_reconciles}]}}")
}

fn diagnostic_event_kind_text(kind: DiagnosticEventKind) -> &'static str {
    match kind {
        DiagnosticEventKind::ServiceStarted => "service_started",
        DiagnosticEventKind::ServiceStopped => "service_stopped",
        DiagnosticEventKind::IpcDenied => "ipc_denied",
        DiagnosticEventKind::WatcherFailed => "watcher_failed",
        DiagnosticEventKind::ReconciliationSucceeded => "reconciliation_succeeded",
        DiagnosticEventKind::ReconciliationFailed => "reconciliation_failed",
        DiagnosticEventKind::PortableChildRestarted => "portable_child_restarted",
    }
}

fn json_diagnostic_subject(subject: &DiagnosticSubject) -> String {
    match subject {
        DiagnosticSubject::Service => "{\"kind\":\"service\"}".to_owned(),
        DiagnosticSubject::FolderRoot(root_id) => {
            format!(
                "{{\"kind\":\"folder_root\",\"root_id\":{}}}",
                root_id.slot()
            )
        }
        DiagnosticSubject::PortableChild => "{\"kind\":\"portable_child\"}".to_owned(),
    }
}

fn diagnostic_subject_fields(subject: &DiagnosticSubject) -> (&'static str, Option<u64>) {
    match subject {
        DiagnosticSubject::Service => ("service", None),
        DiagnosticSubject::FolderRoot(root_id) => ("folder_root", Some(root_id.slot())),
        DiagnosticSubject::PortableChild => ("portable_child", None),
    }
}

fn diagnostic_reason_text(reason: DiagnosticReason) -> &'static str {
    match reason {
        DiagnosticReason::None => "none",
        DiagnosticReason::AccessDenied => "access_denied",
        DiagnosticReason::WatcherUnavailable => "watcher_unavailable",
        DiagnosticReason::ReconciliationFailed => "reconciliation_failed",
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct RepairAction {
    kind: &'static str,
    target: String,
    reason: String,
}

fn repair_actions_for_state(
    status: &StatusResponse,
    roots: &[FolderRootStatus],
) -> Vec<RepairAction> {
    let mut actions = Vec::new();
    for volume in &status.volume_statuses {
        match volume.freshness {
            VolumeFreshness::RebuildRequired => actions.push(RepairAction {
                kind: "rebuild_volume",
                target: volume.root.clone(),
                reason: volume
                    .dirty_reason
                    .clone()
                    .unwrap_or_else(|| "rebuild required".to_owned()),
            }),
            VolumeFreshness::Dirty => actions.push(RepairAction {
                kind: "inspect_volume",
                target: volume.root.clone(),
                reason: volume
                    .dirty_reason
                    .clone()
                    .unwrap_or_else(|| "dirty volume state".to_owned()),
            }),
            VolumeFreshness::Fresh | VolumeFreshness::Replaying => {}
        }
    }
    for root in roots {
        match root.freshness {
            FolderRootFreshness::Stale => actions.push(RepairAction {
                kind: "rescan_folder",
                target: root.id.clone(),
                reason: root
                    .detail
                    .clone()
                    .unwrap_or_else(|| "folder root is stale".to_owned()),
            }),
            FolderRootFreshness::Offline => actions.push(RepairAction {
                kind: "check_folder",
                target: root.id.clone(),
                reason: root
                    .detail
                    .clone()
                    .unwrap_or_else(|| "folder root is offline".to_owned()),
            }),
            FolderRootFreshness::Fresh => {}
        }
    }
    actions
}

fn render_diagnostics_repair_plan(actions: &[RepairAction], output: OutputMode) -> String {
    match output {
        OutputMode::Human => {
            let mut rendered = format!(
                "status=ok\ncommand=diagnostics repair-plan\nactions={}\n",
                actions.len()
            );
            for action in actions {
                rendered.push_str(&format!(
                    "action={} target={} reason={}\n",
                    action.kind, action.target, action.reason
                ));
            }
            rendered
        }
        OutputMode::Json => {
            let actions_json = actions
                .iter()
                .map(|action| {
                    format!(
                        "{{\"kind\":{},\"target\":{},\"reason\":{}}}",
                        json_string(action.kind),
                        json_string(&action.target),
                        json_string(&action.reason)
                    )
                })
                .collect::<Vec<_>>()
                .join(",");
            format!(
                "{{\"status\":\"ok\",\"command\":\"diagnostics repair-plan\",\"actions\":{},\"items\":[{}]}}\n",
                actions.len(),
                actions_json
            )
        }
        OutputMode::Csv => {
            let mut rendered = String::from("kind,target,reason\n");
            for action in actions {
                rendered.push_str(&format!(
                    "{},{},{}\n",
                    action.kind,
                    csv_field(&action.target),
                    csv_field(&action.reason)
                ));
            }
            rendered
        }
        OutputMode::Paths => String::new(),
    }
}

fn render_profile_mutation(command: &str, profile: &UserProfile, output: OutputMode) -> String {
    match output {
        OutputMode::Human => format!(
            "status=ok\ncommand={command}\nsearch_history={}\nrun_history={}\nsaved_filters={}\nbookmarks={}\n",
            profile.search_history().len(),
            profile.run_history().len(),
            profile.saved_filters().len(),
            profile.bookmarks().len()
        ),
        OutputMode::Json => format!(
            "{{\"status\":\"ok\",\"command\":{},\"search_history\":{},\"run_history\":{},\"saved_filters\":{},\"bookmarks\":{}}}\n",
            json_string(command),
            profile.search_history().len(),
            profile.run_history().len(),
            profile.saved_filters().len(),
            profile.bookmarks().len()
        ),
        OutputMode::Csv => format!(
            "command,search_history,run_history,saved_filters,bookmarks\n{},{},{},{},{}\n",
            csv_field(command),
            profile.search_history().len(),
            profile.run_history().len(),
            profile.saved_filters().len(),
            profile.bookmarks().len()
        ),
        OutputMode::Paths => String::new(),
    }
}

fn render_profile_default_path(path: &str, output: OutputMode) -> String {
    match output {
        OutputMode::Human => {
            format!("status=ok\ncommand=profile default-path\npath={path}\n")
        }
        OutputMode::Json => format!(
            "{{\"status\":\"ok\",\"command\":\"profile default-path\",\"path\":{}}}\n",
            json_string(path)
        ),
        OutputMode::Csv => format!("path\n{}\n", csv_field(path)),
        OutputMode::Paths => String::new(),
    }
}

fn render_profile_show(profile: &UserProfile, output: OutputMode) -> String {
    match output {
        OutputMode::Human => format!(
            "status=ok\ncommand=profile show\nhistory_enabled={}\nhistory_limit={}\nsearch_history={}\nrun_history={}\nsaved_filters={}\nbookmarks={}\n",
            profile.settings().is_history_enabled(),
            profile.settings().max_history_entries(),
            profile.search_history().len(),
            profile.run_history().len(),
            profile.saved_filters().len(),
            profile.bookmarks().len()
        ),
        OutputMode::Json => format!(
            "{{\"status\":\"ok\",\"command\":\"profile show\",\"history_enabled\":{},\"history_limit\":{},\"search_history\":{},\"run_history\":{},\"saved_filters\":{},\"bookmarks\":{}}}\n",
            profile.settings().is_history_enabled(),
            profile.settings().max_history_entries(),
            json_string_array(profile.search_history()),
            json_string_array(profile.run_history()),
            json_saved_filters(profile.saved_filters()),
            json_bookmarks(profile.bookmarks())
        ),
        OutputMode::Csv => {
            let mut output = "kind,name,value\n".to_owned();
            for query in profile.search_history() {
                output.push_str(&format!("search,,{}\n", csv_field(query)));
            }
            for path in profile.run_history() {
                output.push_str(&format!("run,,{}\n", csv_field(path)));
            }
            for filter in profile.saved_filters() {
                output.push_str(&format!(
                    "filter,{},{}\n",
                    csv_field(filter.name()),
                    csv_field(filter.query())
                ));
            }
            for bookmark in profile.bookmarks() {
                output.push_str(&format!(
                    "bookmark,{},{}\n",
                    csv_field(bookmark.name()),
                    csv_field(bookmark.path())
                ));
            }
            output
        }
        OutputMode::Paths => String::new(),
    }
}

fn render_file_list_summary(command: &str, entries: usize, output: OutputMode) -> String {
    match output {
        OutputMode::Human => {
            format!("status=ok\ncommand={command}\nentries={entries}\n")
        }
        OutputMode::Json => format!(
            "{{\"status\":\"ok\",\"command\":{},\"entries\":{entries}}}\n",
            json_string(command)
        ),
        OutputMode::Csv => format!("command,entries\n{},{}\n", csv_field(command), entries),
        OutputMode::Paths => String::new(),
    }
}

fn run_alpha_triage_summarize(issues: Vec<AlphaIssue>, output: OutputMode) -> CliOutcome {
    let report = AlphaTriageReport::from_issues(issues);
    CliOutcome {
        exit_code: EXIT_SUCCESS,
        stdout: render_alpha_triage_summary(&report, output),
        stderr: String::new(),
    }
}

fn render_alpha_triage_summary(report: &AlphaTriageReport, output: OutputMode) -> String {
    let correctness = report.count_for(AlphaIssueCategory::Correctness);
    let performance = report.count_for(AlphaIssueCategory::Performance);
    let ux = report.count_for(AlphaIssueCategory::Ux);
    let packaging = report.count_for(AlphaIssueCategory::Packaging);
    let feature = report.count_for(AlphaIssueCategory::Feature);

    match output {
        OutputMode::Human => format!(
            concat!(
                "status=ok\n",
                "command=alpha-triage summarize\n",
                "issues={issues}\n",
                "correctness={correctness}\n",
                "performance={performance}\n",
                "ux={ux}\n",
                "packaging={packaging}\n",
                "feature={feature}\n",
                "high_priority={high_priority}\n",
                "blocks_v1_candidate={blocks_v1_candidate}\n"
            ),
            issues = report.total_issues(),
            correctness = correctness,
            performance = performance,
            ux = ux,
            packaging = packaging,
            feature = feature,
            high_priority = report.high_priority_count(),
            blocks_v1_candidate = report.blocks_v1_candidate(),
        ),
        OutputMode::Json => format!(
            concat!(
                "{{\"status\":\"ok\",\"command\":\"alpha-triage summarize\",",
                "\"issues\":{issues},\"correctness\":{correctness},",
                "\"performance\":{performance},\"ux\":{ux},",
                "\"packaging\":{packaging},\"feature\":{feature},",
                "\"high_priority\":{high_priority},",
                "\"blocks_v1_candidate\":{blocks_v1_candidate}}}\n"
            ),
            issues = report.total_issues(),
            correctness = correctness,
            performance = performance,
            ux = ux,
            packaging = packaging,
            feature = feature,
            high_priority = report.high_priority_count(),
            blocks_v1_candidate = report.blocks_v1_candidate(),
        ),
        OutputMode::Csv => format!(
            concat!(
                "issues,correctness,performance,ux,packaging,feature,high_priority,blocks_v1_candidate\n",
                "{issues},{correctness},{performance},{ux},{packaging},{feature},{high_priority},{blocks_v1_candidate}\n"
            ),
            issues = report.total_issues(),
            correctness = correctness,
            performance = performance,
            ux = ux,
            packaging = packaging,
            feature = feature,
            high_priority = report.high_priority_count(),
            blocks_v1_candidate = report.blocks_v1_candidate(),
        ),
        OutputMode::Paths => String::new(),
    }
}

fn run_v1_regression_check(output: OutputMode) -> CliOutcome {
    let report = run_v1_regression_suite();
    CliOutcome {
        exit_code: if report.all_passed() {
            EXIT_SUCCESS
        } else {
            EXIT_INTERNAL_ERROR
        },
        stdout: render_v1_regression_check(&report, output),
        stderr: String::new(),
    }
}

fn render_v1_regression_check(report: &V1RegressionSuiteReport, output: OutputMode) -> String {
    match output {
        OutputMode::Human => {
            let mut rendered = format!(
                "status={}\ncommand=v1-regression check\nall_passed={}\ngates={}\n",
                if report.all_passed() { "ok" } else { "failed" },
                report.all_passed(),
                report.gates().len()
            );
            for gate in report.gates() {
                rendered.push_str(&format!(
                    "gate={} passed={} detail={}\n",
                    gate.name(),
                    gate.passed(),
                    gate.detail()
                ));
            }
            rendered
        }
        OutputMode::Json => {
            let gates = report
                .gates()
                .iter()
                .map(|gate| {
                    format!(
                        "{{\"gate\":{},\"passed\":{},\"detail\":{}}}",
                        json_string(gate.name()),
                        gate.passed(),
                        json_string(gate.detail())
                    )
                })
                .collect::<Vec<_>>()
                .join(",");
            format!(
                "{{\"status\":{},\"command\":\"v1-regression check\",\"all_passed\":{},\"gates\":[{}]}}\n",
                json_string(if report.all_passed() { "ok" } else { "failed" }),
                report.all_passed(),
                gates
            )
        }
        OutputMode::Csv => {
            let mut rendered = String::from("gate,passed,detail\n");
            for gate in report.gates() {
                rendered.push_str(&format!(
                    "{},{},{}\n",
                    gate.name(),
                    gate.passed(),
                    csv_field(gate.detail())
                ));
            }
            rendered
        }
        OutputMode::Paths => String::new(),
    }
}

fn ipc_response_outcome(response: IpcResponse, output: OutputMode) -> CliOutcome {
    match response {
        IpcResponse::Error { code, message } => CliOutcome {
            exit_code: exit_code_for_ipc_error(code),
            stdout: String::new(),
            stderr: render_error(output, ipc_error_text(code), &message),
        },
        _ => CliOutcome {
            exit_code: EXIT_INTERNAL_ERROR,
            stdout: String::new(),
            stderr: render_error(
                output,
                "internal_error",
                "service returned an unexpected response for this command",
            ),
        },
    }
}

fn service_error_outcome(error: CliServiceError, output: OutputMode) -> CliOutcome {
    match error {
        CliServiceError::ServiceUnavailable { message } => CliOutcome {
            exit_code: EXIT_SERVICE_UNAVAILABLE,
            stdout: String::new(),
            stderr: render_error(
                output,
                "service_unavailable",
                &format!("service unavailable: {message}; start the FFinder service and retry"),
            ),
        },
        CliServiceError::TimedOut { .. } => CliOutcome {
            exit_code: EXIT_CANCELLED,
            stdout: String::new(),
            stderr: render_error(output, "cancelled", "request timed out"),
        },
        CliServiceError::Transport { message } => CliOutcome {
            exit_code: EXIT_INTERNAL_ERROR,
            stdout: String::new(),
            stderr: render_error(output, "internal_error", &message),
        },
    }
}

fn no_results_outcome(output: OutputMode) -> CliOutcome {
    CliOutcome {
        exit_code: EXIT_NO_RESULTS,
        stdout: String::new(),
        stderr: match output {
            OutputMode::Json => {
                "{\"status\":\"no_results\",\"code\":\"no_results\",\"message\":\"no search results\"}\n"
                    .to_owned()
            }
            _ => "status=no_results\nmessage=no search results\n".to_owned(),
        },
    }
}

fn render_error(output: OutputMode, code: &str, message: &str) -> String {
    match output {
        OutputMode::Json => format!(
            "{{\"status\":\"error\",\"code\":{},\"message\":{}}}\n",
            json_string(code),
            json_string(message)
        ),
        _ => format!("status=error\ncode={code}\nmessage={message}\n"),
    }
}

fn map_transport_error(error: PipeTransportError) -> CliServiceError {
    match error.code() {
        PipeTransportErrorCode::Win32 | PipeTransportErrorCode::UnsupportedPlatform => {
            CliServiceError::service_unavailable(format!("{error:?}"))
        }
        _ => CliServiceError::transport(format!("{error:?}")),
    }
}

fn exit_code_for_ipc_error(code: IpcErrorCode) -> i32 {
    match code {
        IpcErrorCode::InvalidQuery
        | IpcErrorCode::PageLimitExceeded
        | IpcErrorCode::RequestTooLarge => EXIT_INVALID_QUERY,
        IpcErrorCode::PermissionDenied => EXIT_PERMISSION_DENIED,
        IpcErrorCode::SearchCancelled | IpcErrorCode::CancellationNotFound => EXIT_CANCELLED,
        IpcErrorCode::AlreadyExists | IpcErrorCode::NotFound => EXIT_USAGE,
        IpcErrorCode::Overloaded => EXIT_SERVICE_UNAVAILABLE,
        IpcErrorCode::UnsupportedVersion | IpcErrorCode::MalformedMessage => EXIT_INTERNAL_ERROR,
    }
}

fn ipc_error_text(code: IpcErrorCode) -> &'static str {
    match code {
        IpcErrorCode::UnsupportedVersion => "unsupported_version",
        IpcErrorCode::MalformedMessage => "malformed_message",
        IpcErrorCode::RequestTooLarge => "request_too_large",
        IpcErrorCode::PageLimitExceeded => "page_limit_exceeded",
        IpcErrorCode::InvalidQuery => "invalid_query",
        IpcErrorCode::SearchCancelled => "cancelled",
        IpcErrorCode::CancellationNotFound => "cancel_not_found",
        IpcErrorCode::PermissionDenied => "permission_denied",
        IpcErrorCode::AlreadyExists => "already_exists",
        IpcErrorCode::NotFound => "not_found",
        IpcErrorCode::Overloaded => "service_unavailable",
    }
}

fn health_text(value: ServiceHealth) -> &'static str {
    match value {
        ServiceHealth::Starting => "starting",
        ServiceHealth::Ready => "ready",
        ServiceHealth::RebuildRequired => "rebuild_required",
    }
}

fn freshness_text(value: VolumeFreshness) -> &'static str {
    match value {
        VolumeFreshness::Fresh => "fresh",
        VolumeFreshness::Replaying => "replaying",
        VolumeFreshness::Dirty => "dirty",
        VolumeFreshness::RebuildRequired => "rebuild_required",
    }
}

fn folder_freshness_text(value: FolderRootFreshness) -> &'static str {
    match value {
        FolderRootFreshness::Fresh => "fresh",
        FolderRootFreshness::Stale => "stale",
        FolderRootFreshness::Offline => "offline",
    }
}

fn optional_generation_text(value: Option<SnapshotGeneration>) -> String {
    value
        .map(|generation| generation.get().to_string())
        .unwrap_or_else(|| "none".to_owned())
}

fn optional_generation_json(value: Option<SnapshotGeneration>) -> String {
    value
        .map(|generation| generation.get().to_string())
        .unwrap_or_else(|| "null".to_owned())
}

fn optional_usize_json(value: Option<usize>) -> String {
    value
        .map(|offset| offset.to_string())
        .unwrap_or_else(|| "null".to_owned())
}

fn json_volume_status(volume: &VolumeStatus) -> String {
    format!(
        "{{\"root\":{},\"freshness\":{},\"dirty_reason\":{}}}",
        json_string(&volume.root),
        json_string(freshness_text(volume.freshness)),
        volume
            .dirty_reason
            .as_deref()
            .map(json_string)
            .unwrap_or_else(|| "null".to_owned())
    )
}

fn json_folder_root_status(root: &FolderRootStatus) -> String {
    format!(
        "{{\"id\":{},\"path\":{},\"freshness\":{},\"detail\":{}}}",
        json_string(&root.id),
        json_string(&root.path),
        json_string(folder_freshness_text(root.freshness)),
        root.detail
            .as_deref()
            .map(json_string)
            .unwrap_or_else(|| "null".to_owned())
    )
}

fn json_search_result_source(source: &SearchResultSource) -> String {
    match source {
        SearchResultSource::Unknown => "{\"kind\":\"unknown\"}".to_owned(),
        SearchResultSource::Volume { root } => {
            format!("{{\"kind\":\"volume\",\"root\":{}}}", json_string(root))
        }
        SearchResultSource::FolderRoot { id } => {
            format!("{{\"kind\":\"folder_root\",\"id\":{}}}", json_string(id))
        }
    }
}

fn search_result_source_fields(source: &SearchResultSource) -> (&'static str, String) {
    match source {
        SearchResultSource::Unknown => ("unknown", String::new()),
        SearchResultSource::Volume { root } => ("volume", root.clone()),
        SearchResultSource::FolderRoot { id } => ("folder_root", id.clone()),
    }
}

fn json_string(value: &str) -> String {
    let mut rendered = String::from("\"");
    for ch in value.chars() {
        match ch {
            '"' => rendered.push_str("\\\""),
            '\\' => rendered.push_str("\\\\"),
            '\n' => rendered.push_str("\\n"),
            '\r' => rendered.push_str("\\r"),
            '\t' => rendered.push_str("\\t"),
            ch if ch.is_control() => rendered.push_str(&format!("\\u{:04x}", ch as u32)),
            ch => rendered.push(ch),
        }
    }
    rendered.push('"');
    rendered
}

fn json_string_array(values: &[String]) -> String {
    let rendered: Vec<String> = values.iter().map(|value| json_string(value)).collect();
    format!("[{}]", rendered.join(","))
}

fn json_saved_filters(filters: &[SavedFilter]) -> String {
    let rendered: Vec<String> = filters
        .iter()
        .map(|filter| {
            format!(
                "{{\"name\":{},\"query\":{}}}",
                json_string(filter.name()),
                json_string(filter.query())
            )
        })
        .collect();
    format!("[{}]", rendered.join(","))
}

fn json_bookmarks(bookmarks: &[Bookmark]) -> String {
    let rendered: Vec<String> = bookmarks
        .iter()
        .map(|bookmark| {
            format!(
                "{{\"name\":{},\"path\":{}}}",
                json_string(bookmark.name()),
                json_string(bookmark.path())
            )
        })
        .collect();
    format!("[{}]", rendered.join(","))
}

fn csv_field(value: &str) -> String {
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_owned()
    }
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

fn general_usage() -> &'static str {
    "usage: ffinder <scan|status|volumes|folders|search|rebuild|diagnostics|alpha-triage|v1-regression|profile|file-list> [options]"
}

fn folders_usage() -> &'static str {
    "usage: ffinder folders [add <id> <path>|remove <id>|rebuild <id> --force] [--output <human|json|csv>]"
}

fn search_usage() -> &'static str {
    "usage: ffinder search <query> [--limit <n>] [--offset <n>] [--timeout-ms <n>] [--output <human|json|csv|paths>]"
}

fn rebuild_usage() -> &'static str {
    "usage: ffinder rebuild <target> --force [--output <human|json|csv>]"
}

fn diagnostics_usage() -> &'static str {
    "usage: ffinder diagnostics <collect|repair-plan|bundle> [args] [--output <human|json|csv>]"
}

fn alpha_triage_usage() -> &'static str {
    "usage: ffinder alpha-triage summarize --issue <id> <correctness|performance|ux|packaging|feature> <critical|high|medium|low> <title> [--issue ...] [--output <human|json|csv>]"
}

fn v1_regression_usage() -> &'static str {
    "usage: ffinder v1-regression check [--output <human|json|csv>]"
}

fn profile_usage() -> &'static str {
    "usage: ffinder profile <default-path|show|record-search|add-filter|add-bookmark> [args] [--output <human|json|csv>]"
}

fn file_list_usage() -> &'static str {
    "usage: ffinder file-list <export|import> <file-list-file> [paths...] [--source <source>] [--output <human|json|csv>]"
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
