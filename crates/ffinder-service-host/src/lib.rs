use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::error::Error;
use std::ffi::OsString;
#[cfg(windows)]
use std::ffi::c_void;
use std::fmt;
use std::path::{Path, PathBuf};
#[cfg(windows)]
use std::ptr::{null, null_mut};
#[cfg(windows)]
use std::sync::atomic::{AtomicPtr, Ordering};
#[cfg(windows)]
use std::sync::{Mutex, OnceLock, mpsc};
#[cfg(windows)]
use std::thread;
use std::time::{Duration, Instant};

use ffinder_core_model::SnapshotGeneration;
use ffinder_daemon::{
    FolderReconciliationError, FolderReconciliationScheduler, FolderReconciliationTickLimits,
    FolderReconciliationTickReport, FolderWatcherPollError, FolderWatcherPollLimits,
    FolderWatcherPollReport, FolderWatcherRuntime, RootWatchOutcome, THREADED_WATCHER_QUEUE_EVENTS,
    ThreadedFolderWatcherRuntime, dispatch_folder_watcher_poll_once, dispatch_root_outcome,
    poll_root_outcomes,
};
use ffinder_ipc::{
    ClientIdentity, FolderRootWatchEventKind, IpcError, IpcRequest, IpcResponse,
    NamedPipeDevServer, NamedPipeName, NamedPipeTransport, PipeTransportError, ServiceCore,
    ServiceLimits, ServiceState, ShutdownPolicy, StopSignal, WakeSignal,
};

pub const DEFAULT_SERVICE_NAME: &str = "FFinderService";
const FOLDER_ROOT_CONFIG_FILE_NAME: &str = "folder-roots.ffroots";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ServiceHostConfig {
    pipe_name: String,
    folder_root_config_path: PathBuf,
    request_limit: Option<usize>,
    windows_service: bool,
}

impl ServiceHostConfig {
    pub fn from_args<I, S>(args: I) -> Result<Self, ServiceHostConfigError>
    where
        I: IntoIterator<Item = S>,
        S: Into<OsString>,
    {
        let mut args = args.into_iter().map(Into::into);
        let _program_name = args.next();
        let mut pipe_name = None;
        let mut folder_root_config_path = None;
        let mut request_limit = None;
        let mut windows_service = false;

        while let Some(arg) = args.next() {
            let arg = os_string_to_string(arg)?;
            match arg.as_str() {
                "--pipe" => {
                    let value = os_string_to_string(take_required_value(&mut args, "--pipe")?)?;
                    validate_pipe_name(&value)?;
                    pipe_name = Some(value);
                }
                "--folder-root-config" => {
                    folder_root_config_path = Some(PathBuf::from(take_required_value(
                        &mut args,
                        "--folder-root-config",
                    )?));
                }
                "--request-limit" => {
                    let raw_limit =
                        os_string_to_string(take_required_value(&mut args, "--request-limit")?)?;
                    request_limit = Some(parse_request_limit(&raw_limit)?);
                }
                "--windows-service" => {
                    windows_service = true;
                }
                _ => return Err(ServiceHostConfigError::UnknownArgument(arg)),
            }
        }

        let pipe_name = match pipe_name {
            Some(name) => name,
            None => NamedPipeName::for_current_user()
                .map_err(|_| ServiceHostConfigError::MissingUserIdentity)?
                .segment()
                .to_owned(),
        };
        let folder_root_config_path = match folder_root_config_path {
            Some(path) => path,
            None => default_folder_root_config_path()?,
        };
        Ok(Self {
            pipe_name,
            folder_root_config_path,
            request_limit,
            windows_service,
        })
    }

    #[must_use]
    pub fn pipe_name(&self) -> &str {
        &self.pipe_name
    }

    #[must_use]
    pub fn folder_root_config_path(&self) -> &Path {
        &self.folder_root_config_path
    }

    #[must_use]
    pub const fn request_limit(&self) -> Option<usize> {
        self.request_limit
    }

    #[must_use]
    pub const fn windows_service(&self) -> bool {
        self.windows_service
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ServiceHostConfigError {
    MissingUserIdentity,
    MissingUserProfile,
    MissingValue(&'static str),
    UnknownArgument(String),
    InvalidUtf8Argument,
    InvalidPipeName(String),
    InvalidRequestLimit(String),
}

impl fmt::Display for ServiceHostConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingUserIdentity => {
                write!(formatter, "cannot identify the current Windows user")
            }
            Self::MissingUserProfile => write!(
                formatter,
                "LOCALAPPDATA must specify an absolute user directory"
            ),
            Self::MissingValue(flag) => write!(formatter, "missing value for {flag}"),
            Self::UnknownArgument(argument) => write!(formatter, "unknown argument {argument}"),
            Self::InvalidUtf8Argument => write!(formatter, "argument is not valid UTF-8"),
            Self::InvalidPipeName(name) => {
                write!(
                    formatter,
                    "invalid pipe name {name}; expected an ffinder-* segment"
                )
            }
            Self::InvalidRequestLimit(limit) => {
                write!(
                    formatter,
                    "invalid request limit {limit}; expected a positive integer"
                )
            }
        }
    }
}

impl Error for ServiceHostConfigError {}

#[derive(Debug)]
pub struct ServiceHostReport {
    requests_served: usize,
    folder_root_config_path: PathBuf,
}

impl ServiceHostReport {
    #[must_use]
    pub const fn requests_served(&self) -> usize {
        self.requests_served
    }

    #[must_use]
    pub fn folder_root_config_path(&self) -> &Path {
        &self.folder_root_config_path
    }
}

#[derive(Debug)]
pub enum ServiceHostError {
    ConfigurationLock(std::io::Error),
    FolderCache(std::io::Error),
    ServiceCore(IpcError),
    Transport(PipeTransportError),
    FolderWatcher(FolderWatcherPollError),
    FolderReconciliation(FolderReconciliationError),
}

impl fmt::Display for ServiceHostError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FolderCache(error) => write!(formatter, "folder cache operation failed: {error}"),
            Self::ConfigurationLock(error) => write!(
                formatter,
                "cannot exclusively open folder settings: {error}"
            ),
            Self::ServiceCore(error) => {
                write!(formatter, "service core initialization failed: {error:?}")
            }
            Self::Transport(error) => write!(formatter, "named-pipe transport failed: {error:?}"),
            Self::FolderWatcher(error) => write!(formatter, "folder watcher failed: {error}"),
            Self::FolderReconciliation(error) => {
                write!(formatter, "folder reconciliation failed: {error}")
            }
        }
    }
}

struct HostSession {
    pipe_name: NamedPipeName,
    folder_root_config_path: PathBuf,
    service: ServiceCore,
    _pipe_guard: ffinder_ipc::PipeReservation,
    _config_guard: std::sync::Arc<std::fs::File>,
}

fn lock_settings(folder_root_config_path: &Path) -> Result<std::fs::File, ServiceHostError> {
    if let Some(parent) = folder_root_config_path.parent() {
        std::fs::create_dir_all(parent).map_err(ServiceHostError::ConfigurationLock)?;
    }
    // The configuration itself is replaced atomically. Keep a separate
    // stable handle, with no Windows sharing, across those replacements.
    let mut lock_path = folder_root_config_path.as_os_str().to_owned();
    lock_path.push(".lock");
    let mut options = std::fs::OpenOptions::new();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(0);
    }
    let config_guard = options
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock_path)
        .map_err(ServiceHostError::ConfigurationLock)?;
    Ok(config_guard)
}

pub use ffinder_ipc::CacheAction;

#[cfg(windows)]
fn default_cache_allowed(config: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    let (Some(home), Some(local)) = (dirs::home_dir(), dirs::data_local_dir()) else {
        return false;
    };
    let expected = local.join("FFinder").join(FOLDER_ROOT_CONFIG_FILE_NAME);
    if !matches!(home.components().next(),Some(std::path::Component::Prefix(prefix)) if matches!(prefix.kind(), std::path::Prefix::Disk(_)))
        || !local
            .as_os_str()
            .eq_ignore_ascii_case(home.join("AppData").join("Local").as_os_str())
        || !config
            .as_os_str()
            .eq_ignore_ascii_case(expected.as_os_str())
    {
        return false;
    }
    // Redirected profiles and reparse points require explicit opt-in.
    expected
        .ancestors()
        .skip(1)
        .all(|path| match std::fs::symlink_metadata(path) {
            Ok(info) => info.is_dir() && info.file_attributes() & 0x400 == 0,
            Err(error) => error.kind() == std::io::ErrorKind::NotFound,
        })
}

#[cfg(not(windows))]
fn default_cache_allowed(_config: &Path) -> bool {
    false
}

/// Changes are serialized with the same exclusive settings guard as the host.
/// A status query is read-only and can run while the service is active.
pub fn manage_folder_cache(config: &Path, action: CacheAction) -> Result<bool, ServiceHostError> {
    let cache = ffinder_index_store::folder_cache::FolderCache::beside(config)
        .with_profile_default(default_cache_allowed(config));
    if action == CacheAction::Status {
        return cache
            .policy()
            .map(|value| value.unwrap_or_else(|| default_cache_allowed(config)))
            .map_err(ServiceHostError::FolderCache);
    }
    let _guard = lock_settings(config)?;
    match action {
        CacheAction::Enable => cache.enable(),
        CacheAction::Disable => cache.clear(true),
        CacheAction::Clear => cache.clear(false),
        CacheAction::Status => unreachable!(),
    }
    .map_err(ServiceHostError::FolderCache)?;
    cache
        .policy()
        .map(|value| value.unwrap_or_else(|| default_cache_allowed(config)))
        .map_err(ServiceHostError::FolderCache)
}
impl HostSession {
    fn open(config: &ServiceHostConfig) -> Result<Self, ServiceHostError> {
        let pipe_name =
            NamedPipeName::new(config.pipe_name()).map_err(ServiceHostError::Transport)?;
        let pipe_guard = pipe_name
            .reserve_host()
            .map_err(ServiceHostError::Transport)?;
        let folder_root_config_path = config.folder_root_config_path().to_path_buf();
        let config_guard = std::sync::Arc::new(lock_settings(&folder_root_config_path)?);
        // Avoid reusing a page generation after restarting the host.
        let epoch = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_micros() as u64;
        let mut service = ServiceCore::with_profile_cache(
            ServiceState::ready(SnapshotGeneration::new(epoch), Vec::new(), Vec::new()),
            ServiceLimits::default(),
            folder_root_config_path.clone(),
            default_cache_allowed(&folder_root_config_path),
        )
        .map_err(ServiceHostError::ServiceCore)?;
        service.bind_cache_owner(&config_guard);
        Ok(Self {
            pipe_name,
            folder_root_config_path,
            service,
            _pipe_guard: pipe_guard,
            _config_guard: config_guard,
        })
    }
}
impl Error for ServiceHostError {}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum FolderRuntimeStartupMode {
    #[default]
    Disabled,
    InjectedTickOnly,
    Autonomous,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FolderWatcherExecutionModel {
    Unavailable,
    Synchronous,
    Nonblocking,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FolderRuntimeStartupPlan {
    mode: FolderRuntimeStartupMode,
    starts_watcher_automatically: bool,
    starts_scheduler_automatically: bool,
}

impl FolderRuntimeStartupPlan {
    #[must_use]
    pub const fn mode(&self) -> FolderRuntimeStartupMode {
        self.mode
    }

    #[must_use]
    pub const fn starts_watcher_automatically(&self) -> bool {
        self.starts_watcher_automatically
    }

    #[must_use]
    pub const fn starts_scheduler_automatically(&self) -> bool {
        self.starts_scheduler_automatically
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FolderRuntimeStartupError {
    NoConfiguredRoots,
    NonblockingWatcherRequired,
    SynchronousWatcherCannotRunAutonomously,
}

impl fmt::Display for FolderRuntimeStartupError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoConfiguredRoots => {
                write!(
                    formatter,
                    "autonomous folder runtime requires a configured root"
                )
            }
            Self::NonblockingWatcherRequired => {
                write!(
                    formatter,
                    "autonomous folder runtime requires a nonblocking watcher"
                )
            }
            Self::SynchronousWatcherCannotRunAutonomously => write!(
                formatter,
                "a synchronous folder watcher cannot run autonomously in service mode"
            ),
        }
    }
}

impl Error for FolderRuntimeStartupError {}

pub fn plan_folder_runtime_startup(
    mode: FolderRuntimeStartupMode,
    watcher: FolderWatcherExecutionModel,
    configured_root_count: usize,
) -> Result<FolderRuntimeStartupPlan, FolderRuntimeStartupError> {
    match mode {
        FolderRuntimeStartupMode::Disabled | FolderRuntimeStartupMode::InjectedTickOnly => {
            Ok(FolderRuntimeStartupPlan {
                mode,
                starts_watcher_automatically: false,
                starts_scheduler_automatically: false,
            })
        }
        FolderRuntimeStartupMode::Autonomous => {
            if configured_root_count == 0 {
                return Err(FolderRuntimeStartupError::NoConfiguredRoots);
            }
            if watcher == FolderWatcherExecutionModel::Synchronous {
                return Err(FolderRuntimeStartupError::SynchronousWatcherCannotRunAutonomously);
            }
            if watcher == FolderWatcherExecutionModel::Unavailable {
                return Err(FolderRuntimeStartupError::NonblockingWatcherRequired);
            }

            Ok(FolderRuntimeStartupPlan {
                mode,
                starts_watcher_automatically: true,
                starts_scheduler_automatically: true,
            })
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FolderRuntimeTickLimits {
    watcher: FolderWatcherPollLimits,
    reconciliation: FolderReconciliationTickLimits,
}

impl FolderRuntimeTickLimits {
    #[must_use]
    pub const fn new(
        watcher: FolderWatcherPollLimits,
        reconciliation: FolderReconciliationTickLimits,
    ) -> Self {
        Self {
            watcher,
            reconciliation,
        }
    }

    #[must_use]
    pub const fn watcher(&self) -> FolderWatcherPollLimits {
        self.watcher
    }

    #[must_use]
    pub const fn reconciliation(&self) -> FolderReconciliationTickLimits {
        self.reconciliation
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FolderRuntimeTickReport {
    watcher: Option<FolderWatcherPollReport>,
    reconciliation: Option<FolderReconciliationTickReport>,
}

impl FolderRuntimeTickReport {
    #[must_use]
    pub const fn watcher(&self) -> Option<&FolderWatcherPollReport> {
        self.watcher.as_ref()
    }

    #[must_use]
    pub const fn reconciliation(&self) -> Option<&FolderReconciliationTickReport> {
        self.reconciliation.as_ref()
    }
}

pub fn run_folder_runtime_tick<W>(
    service: &ServiceCore,
    identity: ClientIdentity,
    watcher: Option<&mut W>,
    scheduler: Option<&mut FolderReconciliationScheduler>,
    now_tick: u64,
    limits: FolderRuntimeTickLimits,
) -> Result<FolderRuntimeTickReport, ServiceHostError>
where
    W: FolderWatcherRuntime,
{
    let watcher = match watcher {
        Some(watcher) => Some(
            dispatch_folder_watcher_poll_once(watcher, service, identity.clone(), limits.watcher())
                .map_err(ServiceHostError::FolderWatcher)?,
        ),
        None => None,
    };
    let reconciliation = match scheduler {
        Some(scheduler) => Some(
            scheduler
                .dispatch_due_reconciliations(service, identity, now_tick, limits.reconciliation())
                .map_err(ServiceHostError::FolderReconciliation)?,
        ),
        None => None,
    };
    Ok(FolderRuntimeTickReport {
        watcher,
        reconciliation,
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WindowsServiceRuntimeState {
    StartPending,
    Running,
    StopPending,
    Stopped,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WindowsServiceRuntimeStatus {
    state: WindowsServiceRuntimeState,
    accepts_stop: bool,
    checkpoint: u32,
    wait_hint_ms: u32,
}

impl WindowsServiceRuntimeStatus {
    #[must_use]
    pub const fn state(&self) -> WindowsServiceRuntimeState {
        self.state
    }

    #[must_use]
    pub const fn accepts_stop(&self) -> bool {
        self.accepts_stop
    }

    #[must_use]
    pub const fn checkpoint(&self) -> u32 {
        self.checkpoint
    }

    #[must_use]
    pub const fn wait_hint_ms(&self) -> u32 {
        self.wait_hint_ms
    }
}

#[must_use]
pub const fn windows_service_status_for_state(
    state: WindowsServiceRuntimeState,
) -> WindowsServiceRuntimeStatus {
    match state {
        WindowsServiceRuntimeState::StartPending => WindowsServiceRuntimeStatus {
            state,
            accepts_stop: false,
            checkpoint: 1,
            wait_hint_ms: 3_000,
        },
        WindowsServiceRuntimeState::Running => WindowsServiceRuntimeStatus {
            state,
            accepts_stop: true,
            checkpoint: 0,
            wait_hint_ms: 0,
        },
        WindowsServiceRuntimeState::StopPending => WindowsServiceRuntimeStatus {
            state,
            accepts_stop: false,
            checkpoint: 1,
            wait_hint_ms: 3_000,
        },
        WindowsServiceRuntimeState::Stopped => WindowsServiceRuntimeStatus {
            state,
            accepts_stop: false,
            checkpoint: 0,
            wait_hint_ms: 0,
        },
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WindowsServiceRuntimeError {
    InvalidWindowsString(&'static str),
    UnsupportedPlatform,
    Win32 { operation: &'static str, code: u32 },
}

impl fmt::Display for WindowsServiceRuntimeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidWindowsString(field) => {
                write!(formatter, "{field} contains an embedded NUL")
            }
            Self::UnsupportedPlatform => {
                write!(formatter, "Windows service runtime is Windows-only")
            }
            Self::Win32 { operation, code } => {
                write!(formatter, "{operation} failed with Win32 error {code}")
            }
        }
    }
}

impl Error for WindowsServiceRuntimeError {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ServiceLifecycleAction {
    Install,
    Start,
    Stop,
    Uninstall,
}

/// How an installed service starts: on demand (default) or automatically at
/// boot (`--auto-start` installs).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ServiceStartMode {
    #[default]
    Demand,
    Auto,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ServiceLifecyclePlan {
    service_name: String,
    executable_path: PathBuf,
    config_path: PathBuf,
    action: ServiceLifecycleAction,
    start_mode: ServiceStartMode,
}

impl ServiceLifecyclePlan {
    #[must_use]
    pub fn service_name(&self) -> &str {
        &self.service_name
    }

    #[must_use]
    pub fn executable_path(&self) -> &Path {
        &self.executable_path
    }

    #[must_use]
    pub fn config_path(&self) -> &Path {
        &self.config_path
    }

    #[must_use]
    pub const fn action(&self) -> ServiceLifecycleAction {
        self.action
    }

    #[must_use]
    pub const fn start_mode(&self) -> ServiceStartMode {
        self.start_mode
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ServiceLifecycleError {
    ExecutablePathMustBeAbsolute,
    ConfigPathMustBeAbsolute,
}

impl fmt::Display for ServiceLifecycleError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ExecutablePathMustBeAbsolute => {
                write!(formatter, "service executable path must be absolute")
            }
            Self::ConfigPathMustBeAbsolute => {
                write!(formatter, "service config path must be absolute")
            }
        }
    }
}

impl Error for ServiceLifecycleError {}

pub trait ServiceManager {
    fn install(&self, plan: &ServiceLifecyclePlan) -> Result<(), ServiceManagerError>;
    fn start(&self, service_name: &str) -> Result<(), ServiceManagerError>;
    fn stop(&self, service_name: &str) -> Result<(), ServiceManagerError>;
    fn uninstall(&self, service_name: &str) -> Result<(), ServiceManagerError>;
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ServiceManagerError {
    WrongLifecycleAction {
        expected: ServiceLifecycleAction,
        actual: ServiceLifecycleAction,
    },
    InvalidWindowsString(&'static str),
    UnsupportedPlatform,
    Win32 {
        operation: &'static str,
        code: u32,
    },
}

impl fmt::Display for ServiceManagerError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongLifecycleAction { expected, actual } => {
                write!(
                    formatter,
                    "wrong lifecycle action: expected {expected:?}, got {actual:?}"
                )
            }
            Self::InvalidWindowsString(field) => {
                write!(formatter, "{field} contains an embedded NUL")
            }
            Self::UnsupportedPlatform => write!(formatter, "SCM adapter is Windows-only"),
            Self::Win32 { operation, code } => {
                write!(formatter, "{operation} failed with Win32 error {code}")
            }
        }
    }
}

impl Error for ServiceManagerError {}

/// The next safe operator action after an administrative service lifecycle
/// command fails. This is deliberately independent of presentation so the
/// CLI, tray elevation helper, and future diagnostics can report the same
/// actionable failure without parsing error text.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ServiceLifecycleRemediation {
    /// Repeat the command from an elevated Administrator prompt.
    RunElevated,
    /// Install the service before attempting this lifecycle action.
    InstallService,
    /// Inspect the service executable, folder-root configuration, and event
    /// logs before retrying the action.
    InspectServiceConfiguration,
}

impl fmt::Display for ServiceLifecycleRemediation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RunElevated => write!(formatter, "run this command from an elevated prompt"),
            Self::InstallService => write!(
                formatter,
                "install the service before retrying this command"
            ),
            Self::InspectServiceConfiguration => write!(
                formatter,
                "inspect the service executable, folder-root configuration, and Windows event logs before retrying"
            ),
        }
    }
}

/// A structured failure from one administrative service lifecycle action.
///
/// The registration-only install action calls `CreateServiceW` once. Windows
/// either creates the registration or reports an error, so an install error
/// never triggers a compensating uninstall that could remove an existing
/// service registration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ServiceLifecycleFailure {
    pub action: ServiceLifecycleAction,
    pub service_name: String,
    pub error: ServiceManagerError,
    pub remediation: ServiceLifecycleRemediation,
}

impl ServiceLifecycleFailure {
    #[must_use]
    pub fn from_manager_error(
        action: ServiceLifecycleAction,
        service_name: impl Into<String>,
        error: ServiceManagerError,
    ) -> Self {
        let remediation = match &error {
            ServiceManagerError::Win32 { code: 5, .. } => ServiceLifecycleRemediation::RunElevated,
            ServiceManagerError::Win32 {
                operation: "OpenServiceW",
                code: 1060,
            } => ServiceLifecycleRemediation::InstallService,
            _ => ServiceLifecycleRemediation::InspectServiceConfiguration,
        };
        Self {
            action,
            service_name: service_name.into(),
            error,
            remediation,
        }
    }
}

impl fmt::Display for ServiceLifecycleFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "service {:?} failed for {}: {}; next: {}",
            self.action, self.service_name, self.error, self.remediation
        )
    }
}

impl Error for ServiceLifecycleFailure {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&self.error)
    }
}

/// Returns the stable process exit code for an administrative lifecycle
/// failure. Only SCM access denied maps to the CLI permission-denied code;
/// all other lifecycle failures remain generic command failures.
#[must_use]
pub const fn lifecycle_failure_exit_code(failure: &ServiceLifecycleFailure) -> i32 {
    match failure.error {
        ServiceManagerError::Win32 { code: 5, .. } => 6,
        _ => 1,
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsServiceManager;

impl WindowsServiceManager {
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    #[must_use]
    pub fn service_binary_path(plan: &ServiceLifecyclePlan) -> String {
        format!(
            "\"{}\" service --windows-service --folder-root-config \"{}\"",
            plan.executable_path().display(),
            plan.config_path().display()
        )
    }

    #[must_use]
    pub const fn map_win32_error(operation: &'static str, code: u32) -> ServiceManagerError {
        ServiceManagerError::Win32 { operation, code }
    }

    pub fn validate_plan_action(
        plan: &ServiceLifecyclePlan,
        expected: ServiceLifecycleAction,
    ) -> Result<(), ServiceManagerError> {
        if plan.action() == expected {
            Ok(())
        } else {
            Err(ServiceManagerError::WrongLifecycleAction {
                expected,
                actual: plan.action(),
            })
        }
    }
}

impl ServiceManager for WindowsServiceManager {
    fn install(&self, plan: &ServiceLifecyclePlan) -> Result<(), ServiceManagerError> {
        Self::validate_plan_action(plan, ServiceLifecycleAction::Install)?;
        install_service_platform(plan)
    }

    fn start(&self, service_name: &str) -> Result<(), ServiceManagerError> {
        start_service_platform(service_name)
    }

    fn stop(&self, service_name: &str) -> Result<(), ServiceManagerError> {
        stop_service_platform(service_name)
    }

    fn uninstall(&self, service_name: &str) -> Result<(), ServiceManagerError> {
        uninstall_service_platform(service_name)
    }
}

pub fn plan_service_lifecycle_action(
    action: ServiceLifecycleAction,
    executable_path: PathBuf,
    config_path: PathBuf,
) -> Result<ServiceLifecyclePlan, ServiceLifecycleError> {
    plan_service_lifecycle_action_with_start_mode(
        action,
        executable_path,
        config_path,
        ServiceStartMode::Demand,
    )
}

pub fn plan_service_lifecycle_action_with_start_mode(
    action: ServiceLifecycleAction,
    executable_path: PathBuf,
    config_path: PathBuf,
    start_mode: ServiceStartMode,
) -> Result<ServiceLifecyclePlan, ServiceLifecycleError> {
    if !executable_path.is_absolute() {
        return Err(ServiceLifecycleError::ExecutablePathMustBeAbsolute);
    }
    if !config_path.is_absolute() {
        return Err(ServiceLifecycleError::ConfigPathMustBeAbsolute);
    }

    Ok(ServiceLifecyclePlan {
        service_name: DEFAULT_SERVICE_NAME.to_owned(),
        executable_path,
        config_path,
        action,
        start_mode,
    })
}

/// Executes exactly one lifecycle operation and returns a typed failure with
/// a safe operator next step. Install remains registration-only: no implicit
/// start or replacement occurs, preserving existing service registrations on
/// failed install attempts.
pub fn execute_service_lifecycle(
    manager: &impl ServiceManager,
    plan: &ServiceLifecyclePlan,
) -> Result<(), ServiceLifecycleFailure> {
    let action = plan.action();
    let result = match action {
        ServiceLifecycleAction::Install => manager.install(plan),
        ServiceLifecycleAction::Start => manager.start(plan.service_name()),
        ServiceLifecycleAction::Stop => manager.stop(plan.service_name()),
        ServiceLifecycleAction::Uninstall => manager.uninstall(plan.service_name()),
    };
    result.map_err(|error| {
        ServiceLifecycleFailure::from_manager_error(action, plan.service_name(), error)
    })
}

#[cfg(not(windows))]
fn install_service_platform(_plan: &ServiceLifecyclePlan) -> Result<(), ServiceManagerError> {
    Err(ServiceManagerError::UnsupportedPlatform)
}

#[cfg(not(windows))]
fn start_service_platform(_service_name: &str) -> Result<(), ServiceManagerError> {
    Err(ServiceManagerError::UnsupportedPlatform)
}

#[cfg(not(windows))]
fn stop_service_platform(_service_name: &str) -> Result<(), ServiceManagerError> {
    Err(ServiceManagerError::UnsupportedPlatform)
}

#[cfg(not(windows))]
fn uninstall_service_platform(_service_name: &str) -> Result<(), ServiceManagerError> {
    Err(ServiceManagerError::UnsupportedPlatform)
}

#[cfg(windows)]
fn install_service_platform(plan: &ServiceLifecyclePlan) -> Result<(), ServiceManagerError> {
    let scm = ScHandle::open_scm(scm_sys::SC_MANAGER_CREATE_SERVICE, "OpenSCManagerW")?;
    let service_name = wide_null(plan.service_name(), "service_name")?;
    let binary_path = WindowsServiceManager::service_binary_path(plan);
    let binary_path = wide_null(&binary_path, "binary_path")?;

    // SAFETY: `scm.raw` is a valid SCM handle from `OpenSCManagerW`; all UTF-16
    // pointers are NUL-terminated and live for the duration of the call; optional
    // parameters are passed as documented null pointers.
    let raw_service = unsafe {
        scm_sys::CreateServiceW(
            scm.raw,
            service_name.as_ptr(),
            service_name.as_ptr(),
            scm_sys::SERVICE_ALL_ACCESS,
            scm_sys::SERVICE_WIN32_OWN_PROCESS,
            match plan.start_mode() {
                ServiceStartMode::Demand => scm_sys::SERVICE_DEMAND_START,
                ServiceStartMode::Auto => scm_sys::SERVICE_AUTO_START,
            },
            scm_sys::SERVICE_ERROR_NORMAL,
            binary_path.as_ptr(),
            null(),
            null_mut(),
            null(),
            null(),
            null(),
        )
    };
    if raw_service.is_null() {
        return Err(last_win32_error("CreateServiceW"));
    }
    let _service = ScHandle { raw: raw_service };
    Ok(())
}

#[cfg(windows)]
fn start_service_platform(service_name: &str) -> Result<(), ServiceManagerError> {
    let scm = ScHandle::open_scm(scm_sys::SC_MANAGER_CONNECT, "OpenSCManagerW")?;
    let service = ScHandle::open_service(&scm, service_name, scm_sys::SERVICE_START)?;

    // SAFETY: `service.raw` is a valid service handle opened with SERVICE_START.
    // No service arguments are passed, so the argument vector pointer is null.
    let started = unsafe { scm_sys::StartServiceW(service.raw, 0, null()) } != 0;
    if started {
        Ok(())
    } else {
        Err(last_win32_error("StartServiceW"))
    }
}

#[cfg(windows)]
fn stop_service_platform(service_name: &str) -> Result<(), ServiceManagerError> {
    let scm = ScHandle::open_scm(scm_sys::SC_MANAGER_CONNECT, "OpenSCManagerW")?;
    let service = ScHandle::open_service(&scm, service_name, scm_sys::SERVICE_STOP)?;
    let mut status = scm_sys::ServiceStatus::default();

    // SAFETY: `service.raw` is a valid service handle opened with SERVICE_STOP,
    // and `status` points to writable storage for the documented output struct.
    let stopped =
        unsafe { scm_sys::ControlService(service.raw, scm_sys::SERVICE_CONTROL_STOP, &mut status) }
            != 0;
    if stopped {
        Ok(())
    } else {
        Err(last_win32_error("ControlService"))
    }
}

#[cfg(windows)]
fn uninstall_service_platform(service_name: &str) -> Result<(), ServiceManagerError> {
    let scm = ScHandle::open_scm(scm_sys::SC_MANAGER_CONNECT, "OpenSCManagerW")?;
    let service = ScHandle::open_service(&scm, service_name, scm_sys::DELETE)?;

    // SAFETY: `service.raw` is a valid service handle opened with DELETE access.
    let deleted = unsafe { scm_sys::DeleteService(service.raw) } != 0;
    if deleted {
        Ok(())
    } else {
        Err(last_win32_error("DeleteService"))
    }
}

#[cfg(windows)]
fn wide_null(value: &str, field: &'static str) -> Result<Vec<u16>, ServiceManagerError> {
    if value.as_bytes().contains(&0) {
        return Err(ServiceManagerError::InvalidWindowsString(field));
    }
    Ok(value.encode_utf16().chain([0]).collect())
}

#[cfg(windows)]
fn last_win32_error(operation: &'static str) -> ServiceManagerError {
    // SAFETY: `GetLastError` has no preconditions and only reads the calling
    // thread's last-error code.
    WindowsServiceManager::map_win32_error(operation, unsafe { scm_sys::GetLastError() })
}

#[cfg(windows)]
struct ScHandle {
    raw: scm_sys::ScHandle,
}

#[cfg(windows)]
impl ScHandle {
    fn open_scm(access: u32, operation: &'static str) -> Result<Self, ServiceManagerError> {
        // SAFETY: Null machine/database names request the local active SCM
        // database, and `access` is one of the documented SCM access masks.
        let raw = unsafe { scm_sys::OpenSCManagerW(null(), null(), access) };
        if raw.is_null() {
            Err(last_win32_error(operation))
        } else {
            Ok(Self { raw })
        }
    }

    fn open_service(
        scm: &Self,
        service_name: &str,
        access: u32,
    ) -> Result<Self, ServiceManagerError> {
        let service_name = wide_null(service_name, "service_name")?;
        // SAFETY: `scm.raw` is a valid SCM handle; `service_name` is
        // NUL-terminated and lives for the duration of the call.
        let raw = unsafe { scm_sys::OpenServiceW(scm.raw, service_name.as_ptr(), access) };
        if raw.is_null() {
            Err(last_win32_error("OpenServiceW"))
        } else {
            Ok(Self { raw })
        }
    }
}

#[cfg(windows)]
impl Drop for ScHandle {
    fn drop(&mut self) {
        // SAFETY: `raw` is either an SCM or service handle returned by an SCM
        // API and owned by this RAII wrapper.
        unsafe {
            let _ = scm_sys::CloseServiceHandle(self.raw);
        }
    }
}

/// Returns whether a Windows service with the given name is registered with
/// the local Service Control Manager. Requires no elevation: connecting to
/// the SCM and querying a service's status are user-level operations.
#[cfg(windows)]
#[must_use]
pub fn windows_service_is_installed(service_name: &str) -> bool {
    const SERVICE_QUERY_STATUS: u32 = 0x0004;
    let Ok(scm) = ScHandle::open_scm(scm_sys::SC_MANAGER_CONNECT, "OpenSCManagerW") else {
        return false;
    };
    ScHandle::open_service(&scm, service_name, SERVICE_QUERY_STATUS).is_ok()
}

/// Returns whether a Windows service is registered; SCM queries are only
/// implemented on Windows.
#[cfg(not(windows))]
#[must_use]
pub fn windows_service_is_installed(_service_name: &str) -> bool {
    false
}

/// Runs the background service role from role-scoped arguments
/// (the argument list after the `service` subcommand). Returns a process exit code.
pub fn run_service_role(role_args: &[String]) -> i32 {
    let mut args: Vec<OsString> = vec!["ffinder-service".into()];
    args.extend(role_args.iter().map(OsString::from));
    let config = match ServiceHostConfig::from_args(args) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("ffinder service configuration error: {error}");
            return 2;
        }
    };
    if config.windows_service() {
        eprintln!("ffinder service: machine service mode is disabled in this per-user release");
        return 2;
    }
    if let Some(request_count) = config.request_limit() {
        // Explicit --request-limit keeps the bounded dev/test loop.
        return match run_service_host_request_count(config, request_count) {
            Ok(report) => {
                println!(
                    "ffinder service stopped after serving {} request(s); folder_root_config={}",
                    report.requests_served(),
                    report.folder_root_config_path().display()
                );
                0
            }
            Err(error) => {
                eprintln!("ffinder service runtime error: {error}");
                1
            }
        };
    }
    // Portable console mode: serve until an authorized shutdown request from
    // the same user that owns this service process.
    let owner_sid = match ffinder_ipc::current_process_user_sid() {
        Ok(sid) => sid,
        Err(error) => {
            eprintln!(
                "ffinder service runtime error: {}",
                ServiceHostError::Transport(error)
            );
            return 1;
        }
    };
    let stop = match StopSignal::new() {
        Ok(stop) => stop,
        Err(error) => {
            eprintln!(
                "ffinder service runtime error: {}",
                ServiceHostError::Transport(error)
            );
            return 1;
        }
    };
    match run_service_host_autonomous(
        config,
        ShutdownPolicy::RequireOwnerSid(owner_sid),
        &stop,
        AutonomousLimits::production(),
    ) {
        Ok(report) => {
            println!(
                "ffinder service stopped after serving {} request(s); folder_root_config={}",
                report.requests_served(),
                report.folder_root_config_path().display()
            );
            0
        }
        Err(error) => {
            eprintln!("ffinder service runtime error: {error}");
            1
        }
    }
}

pub fn run_service_host_once(
    config: ServiceHostConfig,
) -> Result<ServiceHostReport, ServiceHostError> {
    run_service_host_request_count(config, 1)
}

/// Serves named-pipe requests until the stop signal fires or an authorized
/// `Shutdown` request is accepted under the supplied policy.
pub fn run_service_host_until_shutdown(
    config: ServiceHostConfig,
    policy: ShutdownPolicy,
    stop: &StopSignal,
) -> Result<ServiceHostReport, ServiceHostError> {
    let HostSession {
        pipe_name,
        folder_root_config_path,
        service,
        _pipe_guard,
        _config_guard,
    } = HostSession::open(&config)?;
    service.set_shutdown_policy(policy);
    let requests_served = NamedPipeDevServer::serve_until_stopped(&pipe_name, &service, stop)
        .map_err(ServiceHostError::Transport)?;

    Ok(ServiceHostReport {
        requests_served,
        folder_root_config_path,
    })
}

/// Scheduled checks between full scans of a drive without a change journal.
/// The watcher reports changes there, and lost ones cause a scan at once.
const UNJOURNALED_SCAN_FACTOR: u32 = 6;

/// Limits governing the autonomous service runtime's periodic work.
#[derive(Clone, Copy, Debug)]
pub struct AutonomousLimits {
    tick_interval: Duration,
    tick_limits: FolderRuntimeTickLimits,
    reconcile_interval_ticks: u64,
}

impl AutonomousLimits {
    #[must_use]
    pub const fn new(
        tick_interval: Duration,
        tick_limits: FolderRuntimeTickLimits,
        reconcile_interval_ticks: u64,
    ) -> Self {
        Self {
            tick_interval,
            tick_limits,
            reconcile_interval_ticks,
        }
    }

    /// Production defaults: 2 s ticks, bounded per-tick event/root budgets,
    /// scheduled reconciliation roughly every five minutes per root.
    #[must_use]
    pub fn production() -> Self {
        Self::new(
            Duration::from_secs(2),
            FolderRuntimeTickLimits::new(
                FolderWatcherPollLimits::new(THREADED_WATCHER_QUEUE_EVENTS),
                FolderReconciliationTickLimits::new(4),
            ),
            150,
        )
    }

    /// Aggressive settings for integration tests: 100 ms ticks and
    /// reconciliation due every tick.
    #[must_use]
    pub fn for_tests() -> Self {
        Self::new(
            Duration::from_millis(100),
            FolderRuntimeTickLimits::new(
                FolderWatcherPollLimits::new(8),
                FolderReconciliationTickLimits::new(8),
            ),
            1,
        )
    }

    #[must_use]
    pub const fn tick_interval(&self) -> Duration {
        self.tick_interval
    }

    #[must_use]
    pub const fn tick_limits(&self) -> FolderRuntimeTickLimits {
        self.tick_limits
    }

    #[must_use]
    pub const fn reconcile_interval_ticks(&self) -> u64 {
        self.reconcile_interval_ticks
    }
}

/// Runs the autonomous service runtime: interruptible request serving plus
/// periodic watcher draining and scheduled reconciliation on the serving
/// thread, until the stop signal fires or an authorized shutdown is
/// accepted.
///
/// Restart recovery: every configured root is force-reconciled at startup so
/// changes made while the service was stopped are incorporated. Roots whose
/// watcher cannot be opened at startup are reported offline and remain
/// covered by scheduled reconciliation.
pub fn run_service_host_autonomous(
    config: ServiceHostConfig,
    policy: ShutdownPolicy,
    stop: &StopSignal,
    limits: AutonomousLimits,
) -> Result<ServiceHostReport, ServiceHostError> {
    let HostSession {
        pipe_name,
        folder_root_config_path,
        service,
        _pipe_guard,
        _config_guard,
    } = HostSession::open(&config)?;
    service.set_shutdown_policy(policy);

    let wake = WakeSignal::new().map_err(ServiceHostError::Transport)?;
    let roots = service.folder_root_paths();
    let mut watchers = BTreeMap::new();
    let mut scheduler = FolderReconciliationScheduler::new(
        roots.keys().cloned().collect(),
        limits.reconcile_interval_ticks().max(1),
    );
    // Load cached rows immediately. Live scans wait briefly for the first
    // registered directory read, without blocking requests or other roots.
    for (id, path) in roots {
        start_root_watcher(&mut watchers, &service, id, path, &wake);
    }
    for id in scheduler
        .take_due_roots(0, FolderReconciliationTickLimits::new(usize::MAX))
        .map_err(ServiceHostError::FolderReconciliation)?
    {
        service.queue_folder_scan(id);
    }
    // Folders whose watcher lost changes. A routine check does not need as
    // much certainty as these.
    let mut missed = BTreeSet::new();
    let routine_scan_age = limits.tick_interval()
        * u32::try_from(limits.reconcile_interval_ticks())
            .unwrap_or(u32::MAX)
            .saturating_mul(UNJOURNALED_SCAN_FACTOR);
    // Wake signals run extra ticks, so schedules follow elapsed time.
    let started = Instant::now();
    let mut last_tick = started;
    let tick_length = limits.tick_interval().as_millis().max(1);
    let mut tick = |service: &ServiceCore| {
        let now = Instant::now();
        if now.duration_since(last_tick) > (limits.tick_interval() * 4).max(Duration::from_secs(30))
        {
            service.observe_change_gap();
            for id in service.folder_root_paths().into_keys() {
                service.queue_folder_check(id, None);
            }
        }
        last_tick = now;
        let tick_index = (started.elapsed().as_millis() / tick_length) as u64;
        let changes = service.take_folder_root_changes();
        if !changes.is_empty() {
            service.prune_history();
        }
        for (id, path) in changes {
            if let Some(mut watcher) = watchers.remove(&id) {
                watcher.retire();
            }
            scheduler.remove_root(&id);
            if let Some(path) = path {
                scheduler.request_scan(&id, tick_index);
                // New rules can change what is listed without any file change.
                service.queue_folder_scan(id.clone());
                start_root_watcher(&mut watchers, service, id, path, &wake);
            }
        }
        for watcher in watchers.values_mut() {
            let Ok((_, outcomes)) =
                poll_root_outcomes(watcher, service, limits.tick_limits().watcher())
            else {
                service.observe_change_gap();
                continue;
            };
            for outcome in outcomes {
                if let RootWatchOutcome::Targeted { root_id, changes } = outcome {
                    let paths = changes.iter().map(|change| {
                        let moved = change.kind() != FolderRootWatchEventKind::Modified;
                        (change.path().clone(), moved)
                    });
                    service.queue_folder_paths(&root_id, paths);
                    continue;
                }
                service.observe_change_gap();
                for response in dispatch_root_outcome(service, &ClientIdentity::service(), outcome)
                {
                    if let IpcResponse::FolderRootChanged { root } = response {
                        scheduler.request_scan(&root.id, tick_index);
                        missed.insert(root.id);
                    }
                }
            }
        }
        service.flush_changes(false);
        if let Ok(due) = scheduler.take_due_roots(tick_index, limits.tick_limits().reconciliation())
        {
            for id in due {
                if !watchers.contains_key(&id)
                    && let Some(path) = service.folder_root_paths().remove(&id)
                {
                    start_root_watcher(&mut watchers, service, id.clone(), path, &wake);
                    missed.insert(id.clone());
                }
                let age = (!missed.remove(&id)).then_some(routine_scan_age);
                service.queue_folder_check(id, age);
            }
        }
    };
    let requests_served = NamedPipeDevServer::serve_until_stopped_with_wake(
        &pipe_name,
        &service,
        stop,
        limits.tick_interval(),
        &wake,
        &mut tick,
    )
    .map_err(ServiceHostError::Transport)?;

    service.flush_changes(true);
    for watcher in watchers.values_mut() {
        watcher.retire();
    }

    Ok(ServiceHostReport {
        requests_served,
        folder_root_config_path,
    })
}

fn start_root_watcher(
    watchers: &mut BTreeMap<String, ThreadedFolderWatcherRuntime>,
    service: &ServiceCore,
    id: String,
    path: PathBuf,
    wake: &WakeSignal,
) {
    match ThreadedFolderWatcherRuntime::start_background(
        id.clone(),
        path.clone(),
        Some(wake.clone()),
    ) {
        Ok(mut watcher) => {
            if let Some(registered) = watcher.take_registration() {
                service.await_folder_watcher(id.clone(), registered);
            }
            watchers.insert(id, watcher);
        }
        Err(_) => {
            service.handle_request(
                ClientIdentity::service(),
                IpcRequest::FolderRootWatchEvent {
                    id,
                    kind: FolderRootWatchEventKind::Offline,
                    path: path.to_string_lossy().into_owned(),
                },
            );
        }
    }
}

pub fn run_service_host_request_count(
    config: ServiceHostConfig,
    request_count: usize,
) -> Result<ServiceHostReport, ServiceHostError> {
    let HostSession {
        pipe_name,
        folder_root_config_path,
        service,
        _pipe_guard,
        _config_guard,
    } = HostSession::open(&config)?;
    let requests_served =
        NamedPipeDevServer::serve_request_count(&pipe_name, &service, request_count)
            .map_err(ServiceHostError::Transport)?;

    Ok(ServiceHostReport {
        requests_served,
        folder_root_config_path,
    })
}

pub fn run_service_host_request_count_with_folder_runtime<W>(
    config: ServiceHostConfig,
    request_count: usize,
    mut watcher: Option<&mut W>,
    mut scheduler: Option<&mut FolderReconciliationScheduler>,
    limits: FolderRuntimeTickLimits,
) -> Result<ServiceHostReport, ServiceHostError>
where
    W: FolderWatcherRuntime,
{
    let HostSession {
        pipe_name,
        folder_root_config_path,
        service,
        _pipe_guard,
        _config_guard,
    } = HostSession::open(&config)?;

    let mut requests_served = 0;
    while requests_served < request_count {
        run_folder_runtime_tick(
            &service,
            ClientIdentity::service(),
            watcher.as_deref_mut(),
            scheduler.as_deref_mut(),
            requests_served as u64,
            limits,
        )?;
        NamedPipeTransport::serve_one(&pipe_name, &service).map_err(ServiceHostError::Transport)?;
        requests_served += 1;
    }

    Ok(ServiceHostReport {
        requests_served,
        folder_root_config_path,
    })
}

#[cfg(not(windows))]
pub fn run_windows_service(_config: ServiceHostConfig) -> Result<(), WindowsServiceRuntimeError> {
    Err(WindowsServiceRuntimeError::UnsupportedPlatform)
}

#[cfg(windows)]
static WINDOWS_SERVICE_CONFIG: OnceLock<Mutex<Option<ServiceHostConfig>>> = OnceLock::new();
#[cfg(windows)]
static WINDOWS_SERVICE_STOP_SIGNAL: OnceLock<Mutex<Option<StopSignal>>> = OnceLock::new();
#[cfg(windows)]
static WINDOWS_SERVICE_STATUS_HANDLE: AtomicPtr<c_void> = AtomicPtr::new(null_mut());

#[cfg(windows)]
pub fn run_windows_service(config: ServiceHostConfig) -> Result<(), WindowsServiceRuntimeError> {
    {
        let config_slot = WINDOWS_SERVICE_CONFIG.get_or_init(|| Mutex::new(None));
        if let Ok(mut config_slot) = config_slot.lock() {
            *config_slot = Some(config);
        }
    }
    {
        let stop_slot = WINDOWS_SERVICE_STOP_SIGNAL.get_or_init(|| Mutex::new(None));
        if let Ok(mut stop_slot) = stop_slot.lock() {
            *stop_slot = None;
        }
    }
    WINDOWS_SERVICE_STATUS_HANDLE.store(null_mut(), Ordering::SeqCst);

    let mut service_name = wide_null_runtime(DEFAULT_SERVICE_NAME, "service_name")?;
    let mut dispatch_table = [
        scm_sys::ServiceTableEntry {
            service_name: service_name.as_mut_ptr(),
            service_proc: Some(windows_service_main),
        },
        scm_sys::ServiceTableEntry {
            service_name: null_mut(),
            service_proc: None,
        },
    ];

    // SAFETY: `dispatch_table` contains one valid NUL-terminated service name
    // and callback followed by the required null terminator entry. The table
    // storage lives until `StartServiceCtrlDispatcherW` returns.
    let started = unsafe { scm_sys::StartServiceCtrlDispatcherW(dispatch_table.as_mut_ptr()) } != 0;
    if started {
        Ok(())
    } else {
        Err(last_runtime_win32_error("StartServiceCtrlDispatcherW"))
    }
}

#[cfg(windows)]
unsafe extern "system" fn windows_service_main(_argc: u32, _argv: *mut *mut u16) {
    let Ok(service_name) = wide_null_runtime(DEFAULT_SERVICE_NAME, "service_name") else {
        return;
    };
    // SAFETY: `service_name` is NUL-terminated and lives for the duration of
    // the call; `windows_service_control_handler` has the required ABI.
    let status_handle = unsafe {
        scm_sys::RegisterServiceCtrlHandlerW(
            service_name.as_ptr(),
            Some(windows_service_control_handler),
        )
    };
    if status_handle.is_null() {
        return;
    }
    WINDOWS_SERVICE_STATUS_HANDLE.store(status_handle, Ordering::SeqCst);
    let _ = set_windows_service_status(WindowsServiceRuntimeState::StartPending);

    let config = WINDOWS_SERVICE_CONFIG
        .get()
        .and_then(|slot| slot.lock().ok().and_then(|guard| guard.clone()));
    let Some(config) = config else {
        let _ = set_windows_service_status(WindowsServiceRuntimeState::Stopped);
        return;
    };

    let Ok(stop) = StopSignal::new() else {
        let _ = set_windows_service_status(WindowsServiceRuntimeState::Stopped);
        return;
    };
    {
        let stop_slot = WINDOWS_SERVICE_STOP_SIGNAL.get_or_init(|| Mutex::new(None));
        if let Ok(mut stop_slot) = stop_slot.lock() {
            *stop_slot = Some(stop.clone());
        }
    }

    let worker_stop = stop.clone();
    let (finished_tx, finished_rx) = mpsc::channel();
    let worker = thread::spawn(move || {
        // Installed SCM mode: shutdown over IPC requires BUILTIN\
        // Administrators membership on the client's impersonation token; the
        // SCM control handler stops the loop through the shared stop signal.
        let _ = finished_tx.send(run_service_host_autonomous(
            config,
            ShutdownPolicy::RequireAdministrators,
            &worker_stop,
            AutonomousLimits::production(),
        ));
    });

    let _ = set_windows_service_status(WindowsServiceRuntimeState::Running);
    // The worker exits when the SCM control handler signals stop or an
    // authorized IPC shutdown is accepted; recv returns either way.
    let _ = finished_rx.recv();
    let _ = worker.join();
    let _ = set_windows_service_status(WindowsServiceRuntimeState::StopPending);
    let _ = set_windows_service_status(WindowsServiceRuntimeState::Stopped);
}

#[cfg(windows)]
unsafe extern "system" fn windows_service_control_handler(control: u32) {
    if matches!(
        control,
        scm_sys::SERVICE_CONTROL_STOP | scm_sys::SERVICE_CONTROL_SHUTDOWN
    ) {
        if let Some(stop_slot) = WINDOWS_SERVICE_STOP_SIGNAL.get()
            && let Ok(stop_slot) = stop_slot.lock()
            && let Some(stop) = stop_slot.as_ref()
        {
            stop.signal();
        }
        let _ = set_windows_service_status(WindowsServiceRuntimeState::StopPending);
    }
}

#[cfg(windows)]
fn set_windows_service_status(
    state: WindowsServiceRuntimeState,
) -> Result<(), WindowsServiceRuntimeError> {
    let status_handle = WINDOWS_SERVICE_STATUS_HANDLE.load(Ordering::SeqCst);
    if status_handle.is_null() {
        return Err(WindowsServiceRuntimeError::Win32 {
            operation: "RegisterServiceCtrlHandlerW",
            code: 0,
        });
    }
    let status = windows_service_status_for_state(state);
    let mut raw_status = service_status_to_raw(status);
    // SAFETY: `status_handle` was returned by `RegisterServiceCtrlHandlerW`,
    // and `raw_status` points to initialized writable SERVICE_STATUS storage.
    let reported = unsafe { scm_sys::SetServiceStatus(status_handle, &mut raw_status) } != 0;
    if reported {
        Ok(())
    } else {
        Err(last_runtime_win32_error("SetServiceStatus"))
    }
}

#[cfg(windows)]
fn service_status_to_raw(status: WindowsServiceRuntimeStatus) -> scm_sys::ServiceStatus {
    scm_sys::ServiceStatus {
        service_type: scm_sys::SERVICE_WIN32_OWN_PROCESS,
        current_state: match status.state() {
            WindowsServiceRuntimeState::StartPending => scm_sys::SERVICE_START_PENDING,
            WindowsServiceRuntimeState::Running => scm_sys::SERVICE_RUNNING,
            WindowsServiceRuntimeState::StopPending => scm_sys::SERVICE_STOP_PENDING,
            WindowsServiceRuntimeState::Stopped => scm_sys::SERVICE_STOPPED,
        },
        controls_accepted: if status.accepts_stop() {
            scm_sys::SERVICE_ACCEPT_STOP | scm_sys::SERVICE_ACCEPT_SHUTDOWN
        } else {
            0
        },
        win32_exit_code: scm_sys::NO_ERROR,
        service_specific_exit_code: 0,
        check_point: status.checkpoint(),
        wait_hint: status.wait_hint_ms(),
    }
}

#[cfg(windows)]
fn wide_null_runtime(
    value: &str,
    field: &'static str,
) -> Result<Vec<u16>, WindowsServiceRuntimeError> {
    if value.as_bytes().contains(&0) {
        return Err(WindowsServiceRuntimeError::InvalidWindowsString(field));
    }
    Ok(value.encode_utf16().chain([0]).collect())
}

#[cfg(windows)]
fn last_runtime_win32_error(operation: &'static str) -> WindowsServiceRuntimeError {
    // SAFETY: `GetLastError` has no preconditions and only reads the calling
    // thread's last-error code.
    WindowsServiceRuntimeError::Win32 {
        operation,
        code: unsafe { scm_sys::GetLastError() },
    }
}

pub fn default_folder_root_config_path() -> Result<PathBuf, ServiceHostConfigError> {
    let base = env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or(ServiceHostConfigError::MissingUserProfile)?;
    Ok(base.join("FFinder").join(FOLDER_ROOT_CONFIG_FILE_NAME))
}
fn take_required_value<I>(
    args: &mut I,
    flag: &'static str,
) -> Result<OsString, ServiceHostConfigError>
where
    I: Iterator<Item = OsString>,
{
    let Some(value) = args.next() else {
        return Err(ServiceHostConfigError::MissingValue(flag));
    };
    if value.to_string_lossy().starts_with("--") {
        return Err(ServiceHostConfigError::MissingValue(flag));
    }
    Ok(value)
}

fn os_string_to_string(value: OsString) -> Result<String, ServiceHostConfigError> {
    value
        .into_string()
        .map_err(|_| ServiceHostConfigError::InvalidUtf8Argument)
}

fn validate_pipe_name(pipe_name: &str) -> Result<(), ServiceHostConfigError> {
    NamedPipeName::new(pipe_name)
        .map(|_| ())
        .map_err(|_| ServiceHostConfigError::InvalidPipeName(pipe_name.to_owned()))
}

fn parse_request_limit(value: &str) -> Result<usize, ServiceHostConfigError> {
    let limit = value
        .parse::<usize>()
        .map_err(|_| ServiceHostConfigError::InvalidRequestLimit(value.to_owned()))?;
    if limit == 0 {
        return Err(ServiceHostConfigError::InvalidRequestLimit(
            value.to_owned(),
        ));
    }
    Ok(limit)
}

#[cfg(windows)]
mod scm_sys {
    use std::ffi::c_void;

    pub type ScHandle = *mut c_void;

    pub const SC_MANAGER_CONNECT: u32 = 0x0001;
    pub const SC_MANAGER_CREATE_SERVICE: u32 = 0x0002;
    pub const SERVICE_ALL_ACCESS: u32 = 0x000F_01FF;
    pub const SERVICE_START: u32 = 0x0010;
    pub const SERVICE_STOP: u32 = 0x0020;
    pub const DELETE: u32 = 0x0001_0000;
    pub const SERVICE_WIN32_OWN_PROCESS: u32 = 0x0000_0010;
    pub const SERVICE_DEMAND_START: u32 = 0x0000_0003;
    pub const SERVICE_AUTO_START: u32 = 0x0000_0002;
    pub const SERVICE_ERROR_NORMAL: u32 = 0x0000_0001;
    pub const SERVICE_CONTROL_STOP: u32 = 0x0000_0001;
    pub const SERVICE_CONTROL_SHUTDOWN: u32 = 0x0000_0005;
    pub const SERVICE_ACCEPT_STOP: u32 = 0x0000_0001;
    pub const SERVICE_ACCEPT_SHUTDOWN: u32 = 0x0000_0004;
    pub const SERVICE_STOPPED: u32 = 0x0000_0001;
    pub const SERVICE_START_PENDING: u32 = 0x0000_0002;
    pub const SERVICE_STOP_PENDING: u32 = 0x0000_0003;
    pub const SERVICE_RUNNING: u32 = 0x0000_0004;
    pub const NO_ERROR: u32 = 0;

    pub type ServiceStatusHandle = *mut c_void;
    pub type ServiceMainFunction = unsafe extern "system" fn(u32, *mut *mut u16);
    pub type HandlerFunction = unsafe extern "system" fn(u32);

    #[repr(C)]
    pub struct ServiceTableEntry {
        pub service_name: *mut u16,
        pub service_proc: Option<ServiceMainFunction>,
    }

    #[repr(C)]
    #[derive(Default)]
    pub struct ServiceStatus {
        pub service_type: u32,
        pub current_state: u32,
        pub controls_accepted: u32,
        pub win32_exit_code: u32,
        pub service_specific_exit_code: u32,
        pub check_point: u32,
        pub wait_hint: u32,
    }

    #[link(name = "advapi32")]
    unsafe extern "system" {
        pub fn OpenSCManagerW(
            lpMachineName: *const u16,
            lpDatabaseName: *const u16,
            dwDesiredAccess: u32,
        ) -> ScHandle;
        pub fn CreateServiceW(
            hSCManager: ScHandle,
            lpServiceName: *const u16,
            lpDisplayName: *const u16,
            dwDesiredAccess: u32,
            dwServiceType: u32,
            dwStartType: u32,
            dwErrorControl: u32,
            lpBinaryPathName: *const u16,
            lpLoadOrderGroup: *const u16,
            lpdwTagId: *mut u32,
            lpDependencies: *const u16,
            lpServiceStartName: *const u16,
            lpPassword: *const u16,
        ) -> ScHandle;
        pub fn OpenServiceW(
            hSCManager: ScHandle,
            lpServiceName: *const u16,
            dwDesiredAccess: u32,
        ) -> ScHandle;
        pub fn StartServiceW(
            hService: ScHandle,
            dwNumServiceArgs: u32,
            lpServiceArgVectors: *const *const u16,
        ) -> i32;
        pub fn StartServiceCtrlDispatcherW(lpServiceStartTable: *mut ServiceTableEntry) -> i32;
        pub fn RegisterServiceCtrlHandlerW(
            lpServiceName: *const u16,
            lpHandlerProc: Option<HandlerFunction>,
        ) -> ServiceStatusHandle;
        pub fn SetServiceStatus(
            hServiceStatus: ServiceStatusHandle,
            lpServiceStatus: *mut ServiceStatus,
        ) -> i32;
        pub fn ControlService(
            hService: ScHandle,
            dwControl: u32,
            lpServiceStatus: *mut ServiceStatus,
        ) -> i32;
        pub fn DeleteService(hService: ScHandle) -> i32;
        pub fn CloseServiceHandle(hSCObject: ScHandle) -> i32;
        pub fn GetLastError() -> u32;
    }
}
