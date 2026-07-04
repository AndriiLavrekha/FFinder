use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use ffinder_core_model::{FileKey, SnapshotGeneration};
use ffinder_ipc::{
    CURRENT_PROTOCOL_VERSION, CancelRequest, ClientIdentity, FolderRootFreshness, FolderRootStatus,
    IpcErrorCode, IpcRequest, IpcResponse, NamedPipeName, NamedPipeTransport, PageSpec,
    PipeTransportError, PipeTransportErrorCode, RebuildRequest, SearchRequest, ServiceHealth,
    StatusResponse, VolumeFreshness, VolumeStatus,
};
use ffinder_query_engine::SearchResultRow;
use ffinder_query_engine::SearchResultSource;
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
const DEFAULT_SERVICE_PIPE_SEGMENT: &str = "ffinder-service";
const DEFAULT_CLI_CANCELLATION_ID: &str = "cli-search-1";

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
        Some("folders") => {
            let output = parse_output_flags(&args[2..], false)?;
            Ok(CliCommand::Folders { output })
        }
        Some("search") => parse_search_args(&args[2..]),
        Some("rebuild") => parse_rebuild_args(&args[2..]),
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
    "usage: ffinder <scan|status|volumes|folders|search|rebuild> [options]"
}

fn search_usage() -> &'static str {
    "usage: ffinder search <query> [--limit <n>] [--offset <n>] [--timeout-ms <n>] [--output <human|json|csv|paths>]"
}

fn rebuild_usage() -> &'static str {
    "usage: ffinder rebuild <target> --force [--output <human|json|csv>]"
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
